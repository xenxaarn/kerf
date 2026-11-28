#!/usr/bin/env python3
"""Viewport crop/scale/destruction pixels and exact wire errors on an isolated server."""
import json
import os
from pathlib import Path
import select
import signal
import subprocess
import tempfile
import time
from PIL import Image
from nested_smoke import wait_for

ROOT = Path(__file__).resolve().parent.parent
OUT = Path(os.environ.get('KERF_TEST_OUTPUT', str(ROOT / 'test-results/viewport'))).resolve()
BINARY = Path(os.environ.get('KERF_TEST_BINARY', str(ROOT / 'target/debug/kerf'))).resolve()
OUT.mkdir(parents=True, exist_ok=True)
processes, logs = [], []


def launch(name, command, env, **kwargs):
    log = (OUT / (name + '.log')).open('w')
    logs.append(log)
    child = subprocess.Popen(command, env=env, stdout=log, stderr=log,
                             start_new_session=True, **kwargs)
    processes.append(child)
    return child


try:
    metadata = json.loads(subprocess.check_output(['cargo', 'metadata', '--locked', '--format-version', '1'], cwd=ROOT))
    protocol = next(Path(p['manifest_path']).parent for p in metadata['packages'] if p['name'] == 'wayland-protocols')
    for name, relative in [('xdg-shell', 'stable/xdg-shell/xdg-shell.xml'),
                           ('viewporter', 'stable/viewporter/viewporter.xml')]:
        xml = protocol / 'protocols' / relative
        for kind, suffix in [('client-header', '-client.h'), ('private-code', '-protocol.c')]:
            subprocess.run(['wayland-scanner', kind, str(xml), str(OUT / (name + suffix))], check=True, timeout=10)
    subprocess.run(['cc', '-Wall', '-Wextra', '-Werror', '-I' + str(OUT), str(ROOT / 'tests/viewport_client.c'),
                    str(OUT / 'xdg-shell-protocol.c'), str(OUT / 'viewporter-protocol.c'),
                    '-lwayland-client', '-o', str(OUT / 'viewport-client')], check=True, timeout=15)
    with tempfile.TemporaryDirectory(prefix='kerf-viewport-') as tmp:
        root = Path(tmp)
        env = dict(os.environ)
        for key in ('DISPLAY', 'WAYLAND_DISPLAY', 'WAYLAND_SOCKET'):
            env.pop(key, None)
        env.update(XDG_RUNTIME_DIR=tmp, XDG_CONFIG_HOME=str(root / 'config'),
                   LIBGL_ALWAYS_SOFTWARE='1', LC_ALL='C.UTF-8', RUST_LOG='kerf=debug')
        r, w = os.pipe()
        try:
            launch('xvfb', ['Xvfb', '-displayfd', str(w), '-screen', '0', '1280x800x24', '-nolisten', 'tcp'], env, pass_fds=(w,))
        finally:
            os.close(w)
        try:
            assert select.select([r], [], [], 8)[0], 'Xvfb timeout'
            number = os.read(r, 64).decode().strip()
            assert number.isdigit()
            env['DISPLAY'] = ':' + number
        finally:
            os.close(r)
        config = root / 'test.toml'
        config.write_text('allow_screencopy = true\nbackground = [0.0,1.0,0.0,1.0]\n[placement]\norigin = [32,32]\nstep = 0\n')
        server = launch('kerf', [str(BINARY), '--config', str(config), '--socket', 'wayland-viewport'], env)
        wait_for(lambda: (root / 'wayland-viewport').exists(), 'compositor socket')
        client_env = dict(env, WAYLAND_DISPLAY='wayland-viewport')

        def capture():
            subprocess.run(['grim', str(OUT / 'capture.png')], env=client_env, check=True, timeout=5,
                           stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
            with Image.open(OUT / 'capture.png') as image:
                return image.convert('RGB')

        for mode in ('valid', 'destroy'):
            client = launch(mode, [str(OUT / 'viewport-client'), mode], client_env)

            def rendered():
                assert client.poll() is None, (OUT / (mode + '.log')).read_text()
                image = capture()
                if mode == 'valid':
                    return all(image.getpixel(p) == (0, 0, 255) for p in [(40, 40), (220, 140)]) and image.getpixel((240, 160)) == (0, 255, 0)
                return image.getpixel((40, 40)) == (255, 0, 0) and image.getpixel((110, 40)) == (0, 0, 255) and image.getpixel((150, 40)) == (0, 255, 0)

            wait_for(rendered, mode + ' viewport pixels')
            print('PASS viewport ' + ('source crop and destination scaling' if mode == 'valid' else 'destruction restores buffer geometry'), flush=True)
            client.terminate()
            client.wait(timeout=5)
            wait_for(lambda: capture().getpixel((40, 40)) == (0, 255, 0), 'unmap')
        for mode in ('zero', 'duplicate', 'outside'):
            client = launch(mode, [str(OUT / 'viewport-client'), mode], client_env)
            assert client.wait(timeout=8) == 0, (OUT / (mode + '.log')).read_text()
            assert server.poll() is None
            capture()
            print('PASS viewport rejects ' + mode + ' with exact protocol error; server survives', flush=True)
finally:
    for child in reversed(processes):
        if child.poll() is None:
            os.killpg(child.pid, signal.SIGTERM)
            try:
                child.wait(timeout=3)
            except subprocess.TimeoutExpired:
                os.killpg(child.pid, signal.SIGKILL)
                child.wait(timeout=3)
    for log in logs:
        log.close()
