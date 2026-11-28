#!/usr/bin/env python3
"""Opt-in real Xwayland/xterm integration. Build with --features xwayland first."""
import os,re,select,signal,subprocess,tempfile
from pathlib import Path
from PIL import ImageGrab
from Xlib import display
from nested_smoke import wait_for
ROOT=Path(__file__).resolve().parent.parent
BINARY=Path(os.environ.get('KERF_TEST_BINARY',str(ROOT/'target/debug/kerf'))).resolve()
OUT=Path(os.environ.get('KERF_TEST_OUTPUT',str(ROOT/'test-results/xwayland'))).resolve();OUT.mkdir(parents=True,exist_ok=True)
processes=[];logs=[];connection=None

def launch(name,args,env,**kwargs):
    log=(OUT/(name+'.log')).open('w');logs.append(log)
    process=subprocess.Popen(args,env=env,stdout=log,stderr=log,start_new_session=True,**kwargs)
    processes.append(process);return process
try:
    with tempfile.TemporaryDirectory(prefix='kerf-x11-') as tmp:
        root=Path(tmp);env=os.environ.copy()
        for key in ['DISPLAY','WAYLAND_DISPLAY','WAYLAND_SOCKET']:env.pop(key,None)
        env.update(XDG_RUNTIME_DIR=tmp,XDG_CONFIG_HOME=str(root/'xdg'),LIBGL_ALWAYS_SOFTWARE='1',LC_ALL='C.UTF-8',RUST_LOG='kerf=debug')
        r,w=os.pipe()
        launch('xvfb',['Xvfb','-displayfd',str(w),'-screen','0','1280x800x24','-nolisten','tcp'],env,pass_fds=(w,));os.close(w)
        try:
            assert select.select([r],[],[],8)[0]
            env['DISPLAY']=':'+os.read(r,64).decode().strip()
        finally:os.close(r)
        connection=display.Display(env['DISPLAY'])
        config=root/'config.toml';config.write_text('xwayland = true\n')
        server=launch('kerf',[str(BINARY),'--config',str(config),'--socket','wayland-x11'],env)
        def ready():
            text=re.sub(r'\x1b\[[0-9;]*m','',(OUT/'kerf.log').read_text())
            line=next((line for line in text.splitlines() if 'Xwayland ready' in line),'')
            match=re.search(r'display=(\d+)',line)
            return match.group(1) if match else None
        number=wait_for(ready,'Xwayland ready',15)
        xenv=dict(env,DISPLAY=':'+number)
        assert xenv['DISPLAY']!=env['DISPLAY']
        print('PASS separate rootless Xwayland display starts',flush=True)
        def host():
            connection.sync()
            return next((win for win in connection.screen().root.query_tree().children if win.get_wm_name()=='Kerf'),None)
        window=wait_for(host,'host window')
        def xdo(*args):subprocess.run(['xdotool',*map(str,args)],env=env,check=True,capture_output=True,timeout=5)
        def image():return ImageGrab.grab(xdisplay=env['DISPLAY'])
        terminal=launch('xterm',['xterm','-title','Kerf X11 test','-geometry','40x12','-bg','red','-fg','white','-e','sh'],xenv)
        wait_for(lambda:image().getpixel((80,80))[:3]==(255,0,0),'X11 window rendered')
        image().save(OUT/'mapped.png')
        print('PASS X11 surface pairs, maps and renders',flush=True)
        xdo('windowfocus',window.id)
        xdo('type','--clearmodifiers',"printf done > "+str(root/'typed'))
        xdo('key','Return')
        wait_for(lambda:(root/'typed').exists(),'X11 keyboard delivery')
        print('PASS keyboard focus reaches X11 shell',flush=True)
        xdo('key','super+2')
        wait_for(lambda:image().getpixel((80,80))[:3]!=(255,0,0),'workspace hides X11')
        xdo('key','super+1')
        wait_for(lambda:image().getpixel((80,80))[:3]==(255,0,0),'workspace restores X11')
        print('PASS X11 workspace hide/restore',flush=True)
        xid=subprocess.run(['xdotool','search','--name','^Kerf X11 test$'],env=xenv,check=True,capture_output=True,text=True,timeout=5).stdout.strip().splitlines()[-1]
        def geometry():
            text=subprocess.run(['xdotool','getwindowgeometry','--shell',xid],env=xenv,check=True,capture_output=True,text=True,timeout=5).stdout
            return {key:int(value) for key,value in (line.split('=',1) for line in text.splitlines())}
        before=geometry()
        xdo('mousemove',before['X']+50,before['Y']+50)
        xdo('keydown','super');xdo('mousedown',1);xdo('mousemove',before['X']+120,before['Y']+90);xdo('mouseup',1);xdo('keyup','super')
        wait_for(lambda:geometry()['X']!=before['X'],'X11 move coordinates')
        moved=geometry()
        print('PASS compositor move updates X11 coordinates',flush=True)
        xdo('mousemove',moved['X']+50,moved['Y']+50)
        xdo('keydown','super');xdo('mousedown',3);xdo('mousemove',moved['X']+130,moved['Y']+110);xdo('mouseup',3);xdo('keyup','super')
        wait_for(lambda:geometry()['WIDTH']>moved['WIDTH'],'X11 resize geometry')
        print('PASS compositor resize updates X11 dimensions',flush=True)
        normal=geometry()
        xdo('key','super+m')
        wait_for(lambda:geometry()['WIDTH']==1280,'X11 maximize')
        xdo('key','super+m')
        wait_for(lambda:geometry()['WIDTH']==normal['WIDTH'],'X11 restore')
        xdo('key','super+f')
        wait_for(lambda:geometry()['WIDTH']==1280 and geometry()['HEIGHT']==800,'X11 fullscreen')
        xdo('key','super+f')
        wait_for(lambda:geometry()['WIDTH']==normal['WIDTH'],'X11 fullscreen restore')
        print('PASS X11 maximize/fullscreen and restore',flush=True)

        xdo('key','super+q')
        wait_for(lambda:terminal.poll() is not None,'X11 close')
        assert server.poll() is None
        print('PASS compositor close action closes X11 client',flush=True)
        children=Path(f'/proc/{server.pid}/task/{server.pid}/children').read_text().split()
        xpid=next(int(pid) for pid in children if Path(f'/proc/{pid}/comm').read_text().strip()=='Xwayland')
        os.kill(xpid,signal.SIGKILL)
        wait_for(lambda:'Xwayland disconnected' in (OUT/'kerf.log').read_text(),'Xwayland disconnect')
        foot=launch('foot',['foot','--title=Native after X11 crash','sh'],dict(env,WAYLAND_DISPLAY='wayland-x11'))
        wait_for(lambda:image().getpixel((40,40))[:3]==(255,255,255),'native client after X11 crash')
        assert server.poll() is None
        print('PASS Xwayland crash preserves native compositor and clients',flush=True)
        xdo('key','super+shift+e')
        assert server.wait(timeout=8)==0
        assert not (root/'wayland-x11').exists()
        assert not Path(f'/tmp/.X{number}-lock').exists()
        assert not Path(f'/tmp/.X11-unix/X{number}').exists()
        print('PASS normal shutdown cleans owned X11 and Wayland sockets',flush=True)

finally:
    if connection:
        ImageGrab.grab(xdisplay=env['DISPLAY']).save(OUT/'last.png')
    if connection:connection.close()
    for child in reversed(processes):
        if child.poll() is None:os.killpg(child.pid,signal.SIGTERM)
    for child in processes:
        try:child.wait(timeout=3)
        except subprocess.TimeoutExpired:os.killpg(child.pid,signal.SIGKILL);child.wait()
    for log in logs:log.close()
