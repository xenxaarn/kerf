#!/usr/bin/env python3
"""Experimental lock protocol tests using a NON-authenticating test client."""
import os,select,signal,subprocess,tempfile,socket,json,re
from pathlib import Path
from PIL import ImageGrab
from Xlib import display
from nested_smoke import wait_for
ROOT=Path(__file__).resolve().parent.parent
BINARY=Path(os.environ.get('KERF_TEST_BINARY',str(ROOT/'target/debug/kerf'))).resolve()
OUT=Path(os.environ.get('KERF_TEST_OUTPUT',str(ROOT/'test-results/lock'))).resolve();OUT.mkdir(parents=True,exist_ok=True)
processes=[];logs=[];connection=None

def launch(name,args,env,**kwargs):
    log=(OUT/(name+'.log')).open('w');logs.append(log)
    child=subprocess.Popen(args,env=env,stdout=log,stderr=log,start_new_session=True,**kwargs)
    processes.append(child);return child
try:
    cargo_home=Path(os.environ.get('CARGO_HOME',str(Path.home()/'.cargo')))
    xml=next(cargo_home.glob('registry/src/*/wayland-protocols-*/protocols/staging/ext-session-lock/ext-session-lock-v1.xml'))
    subprocess.run(['wayland-scanner','client-header',str(xml),str(OUT/'session-lock-client.h')],check=True,timeout=10)
    subprocess.run(['wayland-scanner','private-code',str(xml),str(OUT/'session-lock-protocol.c')],check=True,timeout=10)
    subprocess.run(['cc','-I'+str(OUT),str(ROOT/'tests/lock_client.c'),str(OUT/'session-lock-protocol.c'),'-lwayland-client','-o',str(OUT/'lock-client')],check=True,timeout=15)
    with tempfile.TemporaryDirectory(prefix='kerf-lock-') as tmp:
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
        config=root/'config.toml';config.write_text('allow_session_lock = true\nallow_screencopy = true\nallow_ipc = true\n'+('xwayland = true\n' if os.environ.get('KERF_TEST_XWAYLAND') else ''))
        server=launch('kerf',[str(BINARY),'--config',str(config),'--socket','wayland-lock'],env)
        wait_for(lambda:(root/'wayland-lock').exists(),'server socket')
        client_env=dict(env,WAYLAND_DISPLAY='wayland-lock')
        def host():
            connection.sync()
            return next((win for win in connection.screen().root.query_tree().children if win.get_wm_name()=='Kerf'),None)
        window=wait_for(host,'host window')
        def xdo(*args):subprocess.run(['xdotool',*map(str,args)],env=env,check=True,capture_output=True,timeout=5)
        def image():return ImageGrab.grab(xdisplay=env['DISPLAY'])
        foot=launch('foot',['foot','sh'],client_env)
        wait_for(lambda:image().getpixel((40,40))[:3]==(255,255,255),'desktop visible')
        xdo('windowfocus',window.id)
        def locker(name):
            eventlog=OUT/(name+'.events');eventlog.write_text('')
            child=launch(name,[str(OUT/'lock-client'),'lock',str(eventlog)],client_env)
            wait_for(lambda:'locked' in eventlog.read_text(),'lock acknowledgement')
            wait_for(lambda:image().getpixel((40,40))[:3]==(128,0,128),'protected lock surface')
            return child,eventlog
        owner,events=locker('owner')
        image().save(OUT/'locked.png')
        print('PASS protected frame acknowledgement and lock surface rendering',flush=True)
        intruder=None
        if os.environ.get('KERF_TEST_XWAYLAND'):
            def xdisplay():
                text=re.sub(r'\x1b\[[0-9;]*m','',(OUT/'kerf.log').read_text())
                line=next((line for line in text.splitlines() if 'Xwayland ready' in line),'')
                match=re.search(r'display=(\d+)',line)
                return match.group(1) if match else None
            number=wait_for(xdisplay,'Xwayland ready')
            intruder=launch('x11-intruder',['xterm','-bg','red','-e','sh','-c','read value; touch '+str(root/'x11-leaked')],dict(client_env,DISPLAY=':'+number))
            wait_for(lambda:'X11 map requested' in (OUT/'kerf.log').read_text(),'X11 mapping while locked')
            assert image().getpixel((40,40))[:3]==(128,0,128)

        xdo('type','--clearmodifiers','touch '+str(root/'leaked'))
        xdo('key','Return')
        wait_for(lambda:'key' in events.read_text(),'locker keyboard input')
        assert not (root/'leaked').exists()
        xdo('key','super+shift+e')
        assert server.poll() is None
        print('PASS input isolated from desktop and exit shortcut blocked',flush=True)
        if intruder:
            assert not (root/'x11-leaked').exists()
            os.killpg(intruder.pid,signal.SIGTERM);intruder.wait(timeout=5)
            print('PASS new X11 windows cannot cover lock or receive lock input',flush=True)

        captured=subprocess.run(['grim',str(OUT/'forbidden.png')],env=client_env,capture_output=True,timeout=10)
        assert captured.returncode!=0
        with socket.socket(socket.AF_UNIX) as peer:
            peer.settimeout(3);peer.connect(str(root/'wayland-lock.kerf-ipc'));peer.sendall(b'{"command":"workspace","number":2}\n')
            response=json.loads(peer.recv(4096));assert not response['ok'] and response['error']=='session locked'
        print('PASS capture and IPC denied while locked',flush=True)
        attacker=subprocess.run([str(OUT/'lock-client'),'attack',str(OUT/'attack.events')],env=client_env,capture_output=True,timeout=10)
        assert attacker.returncode==0,attacker.stderr.decode()
        assert image().getpixel((40,40))[:3]==(128,0,128)
        assert server.poll() is None
        print('PASS foreign unconfirmed unlock cannot release active lock',flush=True)
        xdo('windowsize',window.id,900,600)
        wait_for(lambda:events.read_text().count('configured')>=2,'lock surface resize configure')
        wait_for(lambda:image().getpixel((850,550))[:3]==(128,0,128),'resized output protected')
        print('PASS nested output resize keeps protected content',flush=True)
        os.kill(owner.pid,signal.SIGUSR1);assert owner.wait(timeout=8)==0
        wait_for(lambda:image().getpixel((40,40))[:3]==(255,255,255),'authorized unlock restores desktop')
        xdo('type','--clearmodifiers','touch '+str(root/'restored'));xdo('key','Return')
        wait_for(lambda:(root/'restored').exists(),'desktop input restored')
        print('PASS confirmed owner unlock restores desktop and keyboard',flush=True)
        dead,events=locker('crash')
        os.kill(dead.pid,signal.SIGKILL);dead.wait(timeout=3)
        wait_for(lambda:image().getpixel((40,40))[:3]==(0,0,0),'locker death stays black')
        xdo('key','super+shift+e');assert server.poll() is None
        with socket.socket(socket.AF_UNIX) as peer:
            peer.settimeout(3);peer.connect(str(root/'wayland-lock.kerf-ipc'));peer.sendall(b'{"command":"status"}\n')
            assert json.loads(peer.recv(4096))['error']=='session locked'
        print('PASS locker crash stays locked with black fallback',flush=True)
finally:
    if connection:connection.close()
    for child in reversed(processes):
        if child.poll() is None:os.killpg(child.pid,signal.SIGTERM)
    for child in processes:
        try:child.wait(timeout=3)
        except subprocess.TimeoutExpired:os.killpg(child.pid,signal.SIGKILL);child.wait()
    for log in logs:log.close()
