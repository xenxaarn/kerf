#!/usr/bin/env python3
"""M2 integration: real GTK3 popup, layer, clipboard/primary and cross-client DnD.
Also tests workspaces, resizing, maximize/fullscreen, config reload/keybindings.
Requires nested_smoke dependencies plus /usr/bin/python3 with GTK3/gtk-layer-shell GI.
"""
import os
import re
from pathlib import Path
import select
import signal
import subprocess
import tempfile
import time
from PIL import ImageGrab
from Xlib import display
from nested_smoke import wait_for

ROOT=Path(__file__).resolve().parent.parent
BINARY=Path(os.environ.get('KERF_TEST_BINARY',str(ROOT/'target/debug/kerf'))).resolve()
OUT=Path(os.environ.get('KERF_TEST_OUTPUT',str(ROOT/'test-results/desktop'))).resolve()
OUT.mkdir(parents=True,exist_ok=True)
processes=[];logs=[];results=[];connection=None

def launch(name,args,env):
    log=(OUT/(name+'.log')).open('w');logs.append(log)
    child=subprocess.Popen(args,env=env,stdout=log,stderr=log,start_new_session=True)
    processes.append(child);return child

def passed(text):
    results.append(text);print('PASS '+text,flush=True)

def read(path):
    return path.read_text() if path.exists() else ''

try:
    with tempfile.TemporaryDirectory(prefix='kerf-desktop-') as temp:
        root=Path(temp)
        env=os.environ.copy()
        for k in ['DISPLAY','WAYLAND_DISPLAY','WAYLAND_SOCKET']:env.pop(k,None)
        env.update(XDG_RUNTIME_DIR=temp,XDG_CONFIG_HOME=str(root/'xdg'),LIBGL_ALWAYS_SOFTWARE='1',LC_ALL='C.UTF-8',RUST_LOG='kerf=debug')
        r,w=os.pipe()
        log=(OUT/'xvfb.log').open('w');logs.append(log)
        xvfb=subprocess.Popen(['Xvfb','-displayfd',str(w),'-screen','0','1280x800x24','-nolisten','tcp'],env=env,pass_fds=(w,),stdout=log,stderr=log,start_new_session=True)
        processes.append(xvfb);os.close(w)
        try:
            if not select.select([r],[],[],8)[0]:raise AssertionError('Xvfb timeout')
            number=os.read(r,64).decode().strip()
            assert number.isdigit()
            env['DISPLAY']=':'+number
        finally:os.close(r)
        connection=display.Display(env['DISPLAY'])
        config=root/'config.toml'
        text='background = [0.045,0.055,0.07,1.0]\n[placement]\norigin = [50,80]\nstep = 0\n'
        config.write_text(text)
        server=launch('kerf',[str(BINARY),'--socket','wayland-desktop','--config',str(config)],env)
        wait_for(lambda:(root/'wayland-desktop').exists(),'server socket')
        def host():
            connection.sync()
            return next((w for w in connection.screen().root.query_tree().children if w.get_wm_name()=='Kerf'),None)
        window=wait_for(host,'host window')
        def xdo(*args):subprocess.run(['xdotool',*map(str,args)],env=env,check=True,capture_output=True,timeout=5)
        def image():return ImageGrab.grab(xdisplay=env['DISPLAY'])
        def click(x,y):xdo('mousemove',x,y);xdo('click',1)
        def seen(name,event):return event in read(OUT/(name+'.events'))
        def client(name,panel=False,exclusive=False,maximized=False):
            eventlog=OUT/(name+'.events');eventlog.write_text('')
            args=['/usr/bin/python3',str(ROOT/'tests/gtk_client.py'),'--log',str(eventlog)]
            if panel:args.append('--panel')
            if exclusive:args.append('--exclusive')
            if maximized:args.append('--maximized')
            proc=launch(name,args,dict(env,WAYLAND_DISPLAY='wayland-desktop',GDK_BACKEND='wayland',WAYLAND_DEBUG='client'))
            wait_for(lambda:seen(name,'ready'),name+' ready')
            return proc
        xdo('windowfocus',window.id)
        panel=client('panel',True)
        wait_for(lambda:image().getpixel((10,10))[:3]==(0,0,255),'layer-shell blue panel')
        passed('layer-shell panel maps and renders')
        sender=client('sender')
        time.sleep(.25)
        image().save(OUT/'initial.png')
        launcher=client('launcher',True,True)
        time.sleep(.15)
        xdo('key','a')
        wait_for(lambda:seen('launcher','key:a'),'exclusive layer keyboard delivery')
        xdo('key','Escape')
        assert launcher.wait(timeout=8)==0
        passed('exclusive layer keyboard focus and destruction recovery')
        click(120,110)
        wait_for(lambda:seen('sender','popup-opened'),'popup request')
        time.sleep(.25)
        image().save(OUT/'popup.png')
        click(120,185)
        wait_for(lambda:seen('sender','menu-selected'),'popup click delivery')
        passed('xdg popup positioning/grab/render/input')
        dismissals=read(OUT/'sender.events').count('popup-dismissed')
        click(120,110);time.sleep(.2)
        click(1150,700)
        wait_for(lambda:read(OUT/'sender.events').count('popup-dismissed')>dismissals,'outside click dismisses popup')
        passed('outside click dismisses popup grab')
        receiver=client('receiver')
        time.sleep(.2)
        xdo('mousemove',100,300,'keydown','super','mousedown',1)
        xdo('mousemove','--sync',650,300)
        time.sleep(.1)
        xdo('mouseup',1,'keyup','super')
        image().save(OUT/'two-clients.png')
        click(150,215)
        wait_for(lambda:seen('sender','copied'),'copy ownership')
        click(900,215)
        wait_for(lambda:seen('receiver','clipboard:kerf-clipboard'),'cross-client clipboard')
        wait_for(lambda:seen('receiver','primary:kerf-primary'),'cross-client primary')
        passed('clipboard and primary selection transfer across clients')
        xdo('mousemove',150,300,'mousedown',1)
        wait_for(lambda:seen('sender','source-pressed'),'source receives drag button before motion')
        xdo('mousemove','--sync',220,300)
        wait_for(lambda:seen('sender','drag-started'),'drag start')
        xdo('mousemove','--sync',890,300)
        time.sleep(.15)
        xdo('mousemove','--sync',900,300)
        time.sleep(.3)
        image().save(OUT/'drag.png')
        xdo('mouseup',1)
        wait_for(lambda:seen('receiver','dnd:kerf-dnd'),'cross-client drag/drop payload')
        passed('cross-client drag/drop negotiates and transfers payload')
        xdo('mousemove',300,400,'keydown','super','mousedown',3)
        xdo('mousemove','--sync',400,450)
        time.sleep(.2)
        xdo('mouseup',3,'keyup','super')
        wait_for(lambda:seen('sender','size:500x410'),'interactive resize configure/commit')
        passed('interactive resize commits requested size')
        xdo('mousemove',150,440,'mousedown',1)
        time.sleep(.1)
        xdo('mousemove','--sync',120,420)
        time.sleep(.15)
        xdo('mouseup',1)
        wait_for(lambda:seen('sender','size:530x430'),'client NW resize request')
        passed('client-requested top-left resize validates grab and commits')
        xdo('key','super+2')
        wait_for(lambda:'workspace=2' in re.sub(r'\x1b\[[0-9;]*m','',read(OUT/'kerf.log')),'workspace 2 log')
        # Background returns where sender was, but the layer is still visible.
        wait_for(lambda:image().getpixel((60,90))[:3]==image().getpixel((1200,700))[:3],'workspace hides windows')
        assert image().getpixel((10,10))[:3]==(0,0,255)
        xdo('key','super+1')
        wait_for(lambda:image().getpixel((60,90))[:3]!=image().getpixel((1200,700))[:3],'workspace restores windows')
        passed('workspace isolation preserves layer-shell panel')
        click(150,400)
        xdo('key','super+shift+2')
        time.sleep(.1)
        xdo('key','super+2')
        wait_for(lambda:image().getpixel((60,90))[:3]!=image().getpixel((1200,700))[:3],'send window to workspace')
        passed('send focused window to another workspace')
        receiver.terminate();receiver.wait(timeout=8)
        time.sleep(.1)
        xdo('key','super+1')
        wait_for(lambda:image().getpixel((650,100))[:3]==image().getpixel((1200,700))[:3],'hidden client destroy leaves no ghost')
        xdo('key','super+2')
        passed('destroyed hidden-workspace client does not reappear')
        xdo('key','super+m')
        wait_for(lambda:seen('sender','size:1280x752'),'maximize respects 48px exclusive zone')
        xdo('windowsize',window.id,1000,700)
        wait_for(lambda:seen('sender','size:1000x652'),'expanded window follows host resize')
        xdo('windowsize',window.id,1280,800)
        time.sleep(.2)
        xdo('key','super+m')
        time.sleep(.2)
        xdo('key','super+f')
        wait_for(lambda:seen('sender','size:1280x800'),'fullscreen configure')
        xdo('key','super+f')
        passed('maximize respects panel exclusive zone; fullscreen configures full output')
        initial_max=client('initial-max',maximized=True)
        wait_for(lambda:seen('initial-max','size:1280x752'),'pre-map maximize request')
        # Size allocation is not a mapped/focused frame: wait for real keyboard
        # enter before closing, otherwise the shortcut can close the old client.
        wait_for(lambda:re.search(r'wl_keyboard#\d+\.enter',read(OUT/'initial-max.log')),
                 'initial-max mapped keyboard focus')
        xdo('key','super+q')
        assert initial_max.wait(timeout=8)==0
        passed('client may request maximization before its first mapped buffer')
        config.write_text('not valid toml')
        xdo('key','super+shift+r')
        wait_for(lambda:'reload rejected' in read(OUT/'kerf.log'),'invalid reload rejected')
        assert server.poll() is None
        config.unlink()
        os.mkfifo(config, 0o600)
        xdo('key','super+shift+r')
        wait_for(lambda:'must be a regular file' in read(OUT/'kerf.log'),
                 'FIFO reload rejected without blocking')
        assert server.poll() is None
        config.unlink()
        passed('FIFO configuration reload rejected without freezing desktop')
        new=text.replace('[0.045,0.055,0.07,1.0]','[0.0,1.0,0.0,1.0]')
        for key,action in [('Super+t','terminal'),('Super+q','close'),('Super+Shift+e','exit'),('Super+Shift+r','reload')]:
            new+=f'\n[[bindings]]\nkey = "{key}"\naction = "{action}"\n'
        config.write_text(new)
        xdo('key','super+shift+r')
        wait_for(lambda:image().getpixel((1200,700))[:3]==(0,255,0),'valid reload redraw')
        xdo('key','super+t')
        time.sleep(.4)
        proof=root/'terminal-proof'
        xdo('type','--clearmodifiers',f'printf rebound > {proof}');xdo('key','Return')
        wait_for(lambda:proof.exists() and proof.read_text()=='rebound','rebound terminal shortcut')
        passed('reload is atomic; background and rebound shortcut take effect')
        image().save(OUT/'final.png')
        xdo('key','super+q');time.sleep(.1)
        xdo('key','super+shift+e')
        assert server.wait(timeout=8)==0
        passed('desktop session exits cleanly')
finally:
    if connection:
        try:image().save(OUT/'teardown.png')
        except OSError:pass
        connection.close()
    for child in reversed(processes):
        try:os.killpg(child.pid,signal.SIGTERM)
        except ProcessLookupError:pass
    for child in reversed(processes):
        try:child.wait(timeout=2)
        except subprocess.TimeoutExpired:
            os.killpg(child.pid,signal.SIGKILL);child.wait(timeout=2)
    for log in logs:log.close()
    (OUT/'results.txt').write_text('\n'.join('PASS '+r for r in results)+'\n')
