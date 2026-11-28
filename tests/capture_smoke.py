#!/usr/bin/env python3
"""Real grim screencopy regression under Xvfb; no compositor test hooks."""
import os, select, signal, subprocess, tempfile, socket, json
from pathlib import Path
from PIL import Image
from Xlib import display
from nested_smoke import wait_for
ROOT=Path(__file__).resolve().parent.parent
BINARY=Path(os.environ.get('KERF_TEST_BINARY',str(ROOT/'target/debug/kerf'))).resolve()
OUT=Path(os.environ.get('KERF_TEST_OUTPUT',str(ROOT/'test-results/capture'))).resolve();OUT.mkdir(parents=True,exist_ok=True)
processes=[];logs=[];connection=None

def launch(name,args,env,**kwargs):
    log=(OUT/(name+'.log')).open('w');logs.append(log)
    child=subprocess.Popen(args,env=env,stdout=log,stderr=log,start_new_session=True,**kwargs)
    processes.append(child);return child
try:
    with tempfile.TemporaryDirectory(prefix='kerf-capture-') as tmp:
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
        config=root/'config.toml';config.write_text('allow_screencopy = true\nallow_ipc = true\n')
        server=launch('kerf',[str(BINARY),'--config',str(config),'--socket','wayland-capture'],env)
        wait_for(lambda:(root/'wayland-capture').exists(),'capture socket')
        client_env=dict(env,WAYLAND_DISPLAY='wayland-capture',GDK_BACKEND='wayland')
        ipc_path=root/'wayland-capture.kerf-ipc'
        wait_for(ipc_path.exists,'IPC socket')
        assert ipc_path.stat().st_mode & 0o777 == 0o600
        def ipc(*parts):
            with socket.socket(socket.AF_UNIX) as peer:
                peer.settimeout(4);peer.connect(str(ipc_path))
                for part in parts:peer.sendall(part)
                data=b''
                while b'\n' not in data:
                    chunk=peer.recv(4096)
                    if not chunk:break
                    data+=chunk
                return json.loads(data)
        assert ipc(b'{"command":"sta',b'tus"}\n')['workspace']==1
        assert ipc(b'{"command":"workspace","number":3}\n')['workspace']==3
        assert ipc(b'{"command":"workspace","number":1}\n')['workspace']==1
        assert not ipc(b'{"command":"status","exec":"sh"}\n')['ok']
        print('PASS private IPC permissions, fragmented requests and workspace control',flush=True)
        with socket.socket(socket.AF_UNIX) as peer:
            peer.settimeout(4);peer.connect(str(ipc_path));peer.sendall(b'{')
            assert peer.recv(1)==b''
        print('PASS incomplete IPC request expires without blocking compositor',flush=True)

        def ready_host():
            connection.sync()
            return any(win.get_wm_name()=='Kerf' for win in connection.screen().root.query_tree().children)
        wait_for(ready_host,'host initialized')
        launch('panel',['/usr/bin/python3',str(ROOT/'tests/gtk_client.py'),'--panel','--log',str(OUT/'panel.events')],client_env)
        def capture(name,*args):
            file=OUT/(name+'.png')
            result=subprocess.run(['grim',*args,str(file)],env=client_env,capture_output=True,timeout=10)
            assert result.returncode==0,result.stderr.decode()
            return Image.open(file).convert('RGB')
        wait_for(lambda:capture('full').getpixel((10,10))==(0,0,255),'captured panel at top')
        image=capture('full');assert image.getpixel((10,image.height-10))!=(0,0,255)
        print('PASS full-output SHM capture and orientation',flush=True)
        crop=capture('crop','-g','0,0 80x20');assert crop.size==(80,20);assert crop.getpixel((10,10))==(0,0,255)
        print('PASS region capture dimensions and content',flush=True)
        def host():
            connection.sync()
            return next((win for win in connection.screen().root.query_tree().children if win.get_wm_name()=='Kerf'),None)
        window=wait_for(host,'host window')
        subprocess.run(['xdotool','windowfocus',str(window.id),'mousemove','400','300'],env=env,check=True,timeout=5)
        plain=capture('no-cursor');cursor=capture('cursor','-c')
        assert plain.tobytes()!=cursor.tobytes(),'cursor inclusion must affect pixels'
        print('PASS cursor inclusion is explicit',flush=True)
        cargo_home=Path(os.environ.get('CARGO_HOME',str(Path.home()/'.cargo')))
        xml=next(cargo_home.glob('registry/src/*/wayland-protocols-wlr-*/wlr-protocols/unstable/wlr-screencopy-unstable-v1.xml'))
        subprocess.run(['wayland-scanner','client-header',str(xml),str(OUT/'screencopy-client.h')],check=True,timeout=10)
        subprocess.run(['wayland-scanner','private-code',str(xml),str(OUT/'screencopy-protocol.c')],check=True,timeout=10)
        subprocess.run(['cc','-I'+str(OUT),str(ROOT/'tests/capture_client.c'),str(OUT/'screencopy-protocol.c'),'-lwayland-client','-o',str(OUT/'capture-client')],check=True,timeout=15)
        for mode in ['invalid','double','truncate']:
            result=subprocess.run([str(OUT/'capture-client'),mode],env=client_env,capture_output=True,timeout=10)
            assert result.returncode==0,(mode,result.stderr.decode())
            assert server.poll() is None,mode+' killed compositor'
        assert capture('after-malformed').size==image.size
        print('PASS malformed size, repeated copy and truncated SHM cannot kill compositor',flush=True)

        config.write_text('allow_screencopy = false\n')
        subprocess.run(['xdotool','key','super+shift+r'],env=env,check=True,timeout=5)
        wait_for(lambda:'configuration reloaded' in (OUT/'kerf.log').read_text(),'reload')
        denied=subprocess.run(['grim',str(OUT/'denied.png')],env=client_env,capture_output=True,timeout=10)
        assert denied.returncode!=0
        wait_for(lambda:not ipc_path.exists(),'IPC permission revoked and socket removed')
        assert server.poll() is None
        print('PASS reload immediately revokes capture',flush=True)
        # Existing files must never be treated as stale sockets and deleted.
        config.write_text('allow_ipc = true\n')
        collision_path=root/'wayland-collision.kerf-ipc';collision_path.write_text('preserve me')
        collision=launch('collision',[str(BINARY),'--config',str(config),'--socket','wayland-collision'],env)
        assert collision.wait(timeout=10)!=0
        assert collision_path.read_text()=='preserve me'
        print('PASS IPC collision preserves existing files',flush=True)
        # Defaults expose neither the capture global nor the control socket.
        config.write_text('')
        default=launch('default',[str(BINARY),'--config',str(config),'--socket','wayland-default'],env)
        wait_for(lambda:(root/'wayland-default').exists(),'default socket')
        denied=subprocess.run(['grim',str(OUT/'default-denied.png')],env=dict(client_env,WAYLAND_DISPLAY='wayland-default'),capture_output=True,timeout=10)
        assert denied.returncode!=0 and b'screencopy' in denied.stderr.lower(),denied.stderr.decode()
        assert not (root/'wayland-default.kerf-ipc').exists()
        assert default.poll() is None
        print('PASS capture and IPC stay disabled by default',flush=True)

finally:
    if connection:connection.close()
    for child in reversed(processes):
        if child.poll() is None:os.killpg(child.pid,signal.SIGTERM)
    for child in processes:
        try:child.wait(timeout=3)
        except subprocess.TimeoutExpired:os.killpg(child.pid,signal.SIGKILL);child.wait()
    for log in logs:log.close()
