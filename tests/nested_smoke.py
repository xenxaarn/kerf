#!/usr/bin/env python3
"""Opt-in, bounded Xvfb/foot integration regression test. No production hooks.
Requires Xvfb, foot, xdotool, Python Pillow and python-xlib. Run after cargo build.
Logs and screenshots are retained under --output, including on failure.
"""
import argparse
import os
from pathlib import Path
import select
import shutil
import signal
import subprocess
import tempfile
import time

from PIL import ImageGrab
from Xlib import X, display, protocol


def wait_for(predicate, label, timeout=8):
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        value = predicate()
        if value:
            return value
        time.sleep(0.04)
    raise AssertionError(f"timed out: {label}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--binary', type=Path, default=Path('target/debug/kerf'))
    parser.add_argument('--output', type=Path, default=Path('test-results/nested'))
    args = parser.parse_args()
    binary = args.binary.resolve()
    if not binary.is_file():
        raise SystemExit('Build first: cargo build --locked')
    tools = {name: shutil.which(name) for name in ['Xvfb', 'foot', 'xdotool']}
    if not all(tools.values()):
        raise SystemExit(f'Missing test tools: {tools}')
    args.output.mkdir(parents=True, exist_ok=True)
    processes, logs = [], []
    results = []
    connection = None

    def launch(name, command, env, **kwargs):
        log = (args.output / f'{name}.log').open('w')
        logs.append(log)
        child = subprocess.Popen(command, env=env, stdout=log, stderr=log,
                                 start_new_session=True, **kwargs)
        processes.append(child)
        return child

    def passed(message):
        results.append(message)
        print(f'PASS {message}', flush=True)

    try:
        with tempfile.TemporaryDirectory(prefix='kerf-smoke-') as tmp:
            root = Path(tmp)
            env = os.environ.copy()
            for key in ['WAYLAND_DISPLAY', 'WAYLAND_SOCKET', 'DISPLAY']:
                env.pop(key, None)
            env.update(XDG_RUNTIME_DIR=tmp, XDG_CONFIG_HOME=str(root / 'config'),
                       LIBGL_ALWAYS_SOFTWARE='1', LC_ALL='C.UTF-8', RUST_LOG='kerf=debug')
            read_fd, write_fd = os.pipe()
            try:
                launch('xvfb', [tools['Xvfb'], '-displayfd', str(write_fd), '-screen',
                               '0', '1280x800x24', '-nolisten', 'tcp'], env,
                       pass_fds=(write_fd,))
                os.close(write_fd)
                write_fd = None
                if not select.select([read_fd], [], [], 8)[0]:
                    raise AssertionError('Xvfb startup timeout')
                number = os.read(read_fd, 64).decode().strip()
                if not number.isdigit():
                    raise AssertionError(f'Invalid Xvfb display: {number!r}')
                env['DISPLAY'] = ':' + number
            finally:
                os.close(read_fd)
                if write_fd is not None:
                    os.close(write_fd)
            connection = display.Display(env['DISPLAY'])

            def xdo(*arguments):
                subprocess.run([tools['xdotool'], *map(str, arguments)], env=env,
                               check=True, capture_output=True, timeout=5)

            def host_window():
                connection.sync()
                for window in connection.screen().root.query_tree().children:
                    if window.get_wm_name() == 'Kerf':
                        return window
                return None

            def capture():
                return ImageGrab.grab(xdisplay=env['DISPLAY'])

            server = launch('kerf', [str(binary), '--socket', 'wayland-test'], env)
            socket = root / 'wayland-test'
            wait_for(lambda: socket.exists(), 'Wayland socket')
            window = wait_for(host_window, 'host window')
            passed('socket and nested host startup')
            collision = launch('collision', [str(binary), '--socket', 'wayland-test'], env)
            assert collision.wait(timeout=8) != 0, 'duplicate socket must fail'
            assert server.poll() is None, 'socket collision killed original server'
            assert 'bind Wayland socket' in (args.output / 'collision.log').read_text()
            passed('socket collision fails safely')
            xdo('windowfocus', window.id)
            client_env = dict(env, WAYLAND_DISPLAY='wayland-test')
            client = launch('foot', [tools['foot'], '--title=Kerf smoke', 'sh'], client_env)
            # A white client-side title bar proves SHM mapping and GLES composition.
            wait_for(lambda: capture().getpixel((40, 40))[:3] == (255, 255, 255),
                     'rendered terminal title bar')
            capture().save(args.output / 'mapped.png')
            proof = root / 'keyboard-proof'
            xdo('type', '--clearmodifiers', f'printf keyboard-ok > {proof}')
            xdo('key', 'Return')
            wait_for(lambda: proof.exists() and proof.read_text() == 'keyboard-ok', 'keyboard input')
            passed('foot mapping, rendering and keyboard delivery')
            xdo('mousemove', 200, 140, 'keydown', 'super', 'mousedown', 1)
            time.sleep(0.1)
            xdo('mousemove', '--sync', 450, 290)
            wait_for(lambda: capture().getpixel((290, 190))[:3] == (255, 255, 255),
                     'Super-drag displacement')
            xdo('mouseup', 1, 'keyup', 'super')
            capture().save(args.output / 'moved.png')
            passed('Super-drag changes rendered window position')
            xdo('mousemove', 500, 195)
            time.sleep(0.1)
            xdo('mousedown', 1)
            # Allow the client's xdg move request to reach the compositor before
            # sending motion; host input and Wayland requests are separate queues.
            time.sleep(0.15)
            xdo('mousemove', '--sync', 580, 230)
            wait_for(lambda: capture().getpixel((600, 230))[:3] == (255, 255, 255),
                     'client title-bar drag displacement')
            xdo('mouseup', 1)
            passed('client title-bar drag uses validated xdg move')
            xdo('key', 'super+q')
            client.wait(timeout=8)
            assert server.poll() is None
            passed('Super+Q closes focused client, compositor survives')
            # A new mapped title bar after shortcut proves actual terminal launch.
            xdo('key', 'super+Return')
            wait_for(lambda: capture().getpixel((40, 40))[:3] == (255, 255, 255),
                     'shortcut-spawned terminal')
            passed('Super+Enter launches terminal')
            # Kill a client through its shell to exercise an abrupt disconnect.
            xdo('type', '--clearmodifiers', 'kill -9 $PPID')
            xdo('key', 'Return')
            wait_for(lambda: 'client disconnected' in (args.output / 'kerf.log').read_text()
                     and capture().getpixel((40, 40))[:3] != (255, 255, 255), 'client disconnect')
            assert server.poll() is None
            passed('abrupt client disconnect does not stop compositor')
            xdo('key', 'super+shift+e')
            assert server.wait(timeout=8) == 0
            wait_for(lambda: not socket.exists(), 'socket cleanup')
            passed('exit shortcut and socket cleanup')
            empty_path = root / 'empty-path'
            empty_path.mkdir()
            no_terminal_env = dict(env, PATH=str(empty_path))
            server = launch('no-terminal', [str(binary), '--socket', 'wayland-test'], no_terminal_env)
            wait_for(lambda: socket.exists(), 'second socket')
            window = wait_for(host_window, 'second host window')
            xdo('windowfocus', window.id)
            xdo('key', 'super+Return')
            wait_for(lambda: 'No usable terminal found' in (args.output / 'no-terminal.log').read_text(),
                     'missing terminal diagnostic')
            assert server.poll() is None
            passed('missing terminals warn without crashing')
            window.send_event(protocol.event.ClientMessage(
                window=window, client_type=connection.intern_atom('WM_PROTOCOLS'),
                data=(32, [connection.intern_atom('WM_DELETE_WINDOW'), X.CurrentTime, 0, 0, 0])),
                event_mask=0)
            connection.sync()
            assert server.wait(timeout=8) == 0
            wait_for(lambda: not socket.exists(), 'host close socket cleanup')
            passed('host close exits cleanly and removes socket')
            # Check runtime config effects, not only parsing. The first terminal
            # candidate is deliberately absent; the second receives argv intact.
            import json
            proof = root / 'configured-proof'
            configured = root / 'custom.toml'
            commands = [[str(root / 'absent-terminal')],
                        [tools['foot'], '--title=Configured terminal', 'sh', '-c',
                         f'printf configured > {proof}; exec sh']]
            configured.write_text('terminals = ' + json.dumps(commands) + '\n'
                                  'background = [1.0, 0.0, 0.0, 1.0]\n'
                                  '[placement]\norigin = [100, 80]\nstep = 10\nwrap_after = 4\n')
            server = launch('configured', [str(binary), '--socket', 'wayland-test',
                                           '--config', str(configured)], env)
            wait_for(lambda: socket.exists(), 'configured socket')
            window = wait_for(host_window, 'configured host window')
            xdo('windowfocus', window.id)
            wait_for(lambda: capture().getpixel((10, 10))[:3] == (255, 0, 0),
                     'configured red background')
            passed('configured background reaches renderer')
            xdo('key', 'super+Return')
            wait_for(lambda: proof.exists() and proof.read_text() == 'configured',
                     'configured terminal arguments and fallback')
            wait_for(lambda: capture().getpixel((400, 90))[:3] == (255, 255, 255),
                     'configured placement')
            capture().save(args.output / 'configured.png')
            passed('configured terminal argv, fallback and placement')
            xdo('key', 'super+q')
            wait_for(lambda: capture().getpixel((400, 90))[:3] == (255, 0, 0), 'configured client close')
            xdo('key', 'super+shift+e')
            assert server.wait(timeout=8) == 0
    finally:
        if connection is not None:
            try:
                ImageGrab.grab(xdisplay=env['DISPLAY']).save(args.output / 'final.png')
            except OSError:
                pass
            connection.close()
        # Kill each test-owned process group, including any launched terminals.
        for process in reversed(processes):
            try:
                os.killpg(process.pid, signal.SIGTERM)
            except ProcessLookupError:
                pass
        for process in reversed(processes):
            try:
                process.wait(timeout=2)
            except subprocess.TimeoutExpired:
                os.killpg(process.pid, signal.SIGKILL)
                process.wait(timeout=2)
        for log in logs:
            log.close()
        (args.output / 'results.txt').write_text('\n'.join('PASS ' + r for r in results) + '\n')


if __name__ == '__main__':
    main()
