#!/usr/bin/env python3
"""Bounded persistent-server churn and Linux process metrics; not hardware certification."""
import argparse
import hashlib
import platform
import json
import os
from pathlib import Path
import select
import signal
import socket
import subprocess
import tempfile
import time

from nested_smoke import wait_for

ROOT = Path(__file__).resolve().parent.parent


def metrics(pid):
    proc = Path('/proc') / str(pid)
    fields = (proc / 'stat').read_text().rsplit(')', 1)[1].split()
    return {'cpu_seconds': (int(fields[11]) + int(fields[12])) / os.sysconf('SC_CLK_TCK'),
            'rss_bytes': int((proc / 'statm').read_text().split()[1]) * os.sysconf('SC_PAGE_SIZE'),
            'fds': len(list((proc / 'fd').iterdir()))}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--binary', type=Path, default=ROOT / 'target/release/kerf')
    parser.add_argument('--output', type=Path, default=ROOT / 'test-results/stability')
    parser.add_argument('--cycles', type=int, default=100)
    parser.add_argument('--idle-seconds', type=float, default=10)
    args = parser.parse_args()
    if not 10 <= args.cycles <= 10000 or not 1 <= args.idle_seconds <= 3600:
        parser.error('cycles must be 10..10000 and idle-seconds 1..3600')
    binary = args.binary.resolve()
    if not binary.is_file():
        parser.error('build the requested binary first')
    args.output.mkdir(parents=True, exist_ok=True)
    processes, logs, samples, latencies = [], [], [], []
    report = {'passed': False, 'cycles_requested': args.cycles, 'cycles_completed': 0,
              'environment': 'Xvfb, software GLES, single output; compositor process only',
              'binary': str(binary), 'samples': samples,
              'binary_sha256': hashlib.sha256(binary.read_bytes()).hexdigest(),
              'kernel': platform.release(), 'architecture': platform.machine(),
              'logical_cpus': os.cpu_count(),
              'source_commit': subprocess.check_output(['git', 'rev-parse', 'HEAD'], cwd=ROOT, text=True).strip(),
              'dirty_tree': bool(subprocess.check_output(['git', 'status', '--porcelain'], cwd=ROOT, text=True).strip())}

    def launch(name, command, env, **kwargs):
        log = (args.output / (name + '.log')).open('w')
        logs.append(log)
        child = subprocess.Popen(command, env=env, stdout=log, stderr=log,
                                 start_new_session=True, **kwargs)
        processes.append(child)
        return child

    try:
        with tempfile.TemporaryDirectory(prefix='kerf-stability-') as tmp:
            root = Path(tmp)
            env = dict(os.environ)
            for key in ('DISPLAY', 'WAYLAND_DISPLAY', 'WAYLAND_SOCKET'):
                env.pop(key, None)
            env.update(XDG_RUNTIME_DIR=tmp, XDG_CONFIG_HOME=str(root / 'config'),
                       LIBGL_ALWAYS_SOFTWARE='1', LC_ALL='C.UTF-8', RUST_LOG='warn')
            r, w = os.pipe()
            try:
                launch('xvfb', ['Xvfb', '-displayfd', str(w), '-screen', '0',
                               '1280x800x24', '-nolisten', 'tcp'], env, pass_fds=(w,))
            finally:
                os.close(w)
            try:
                if not select.select([r], [], [], 8)[0]:
                    raise AssertionError('Xvfb startup timeout')
                number = os.read(r, 64).decode().strip()
                assert number.isdigit(), 'invalid Xvfb display'
                env['DISPLAY'] = ':' + number
            finally:
                os.close(r)
            config = root / 'test.toml'
            config.write_text('allow_ipc = true\n')
            server = launch('kerf', [str(binary), '--config', str(config),
                                     '--socket', 'wayland-stability'], env)
            ipc_path = root / 'wayland-stability.kerf-ipc'
            wait_for(ipc_path.exists, 'IPC startup')

            def request(command):
                start = time.monotonic()
                with socket.socket(socket.AF_UNIX) as peer:
                    peer.settimeout(3)
                    peer.connect(str(ipc_path))
                    peer.sendall((json.dumps(command) + '\n').encode())
                    data = b''
                    while b'\n' not in data:
                        chunk = peer.recv(4096)
                        assert chunk, 'IPC closed without reply'
                        data += chunk
                        assert len(data) <= 8192, 'unbounded response'
                reply = json.loads(data)
                assert reply['ok'], reply
                latencies.append(time.monotonic() - start)
                return reply

            baseline_fds = metrics(server.pid)['fds']
            stalled = []
            try:
                for _ in range(32):
                    peer = socket.socket(socket.AF_UNIX)
                    stalled.append(peer)
                    peer.settimeout(3)
                    peer.connect(str(ipc_path))
                    peer.sendall(b'{')
                time.sleep(0.2)
                # The server admits at most sixteen pending peers, then drops excess.
                peak = metrics(server.pid)['fds']
                assert peak <= baseline_fds + 16, 'IPC peer count exceeded admission limit'
                time.sleep(2.2)
                assert request({'command': 'status'})['windows'] == 0
                report['ipc_admission'] = {'connections_attempted': 32,
                                           'fd_delta_while_stalled': peak - baseline_fds,
                                           'recovered_after_deadline': True}
            finally:
                for peer in stalled:
                    peer.close()

            client_env = dict(env, WAYLAND_DISPLAY='wayland-stability')

            def cycle(index):
                client = launch('client', ['foot', '--title=Stability fixture',
                                          'sh', '-c', 'exec sleep 60'], client_env)
                wait_for(lambda: request({'command': 'status'})['windows'] == 1,
                         'client mapping')
                for workspace in (2, 1):
                    reply = request({'command': 'workspace', 'number': workspace})
                    assert reply['workspace'] == workspace
                # Alternate graceful disconnect and abrupt death on one persistent server.
                os.killpg(client.pid, signal.SIGKILL if index % 2 else signal.SIGTERM)
                client.wait(timeout=5)
                wait_for(lambda: request({'command': 'status'})['windows'] == 0,
                         'client cleanup')
                assert server.poll() is None, 'compositor exited during churn'
                processes.remove(client)
                logs.pop().close()

            for index in range(10):
                cycle(index)
            # Wait for delayed cleanup before the warmed-up baseline; sampling itself
            # does not issue IPC or redraw requests during the idle measurement.
            time.sleep(1)
            before = metrics(server.pid)
            start = time.monotonic()
            time.sleep(args.idle_seconds)
            after = metrics(server.pid)
            elapsed = time.monotonic() - start
            report['idle'] = {'seconds': elapsed,
                              'cpu_percent_one_core': 100 * (after['cpu_seconds'] - before['cpu_seconds']) / elapsed,
                              'rss_bytes': after['rss_bytes'], 'fds': after['fds']}
            baseline = after
            samples.append(dict(cycle=0, **baseline))
            start = time.monotonic()
            for index in range(args.cycles):
                cycle(index)
                report['cycles_completed'] = index + 1
                if (index + 1) % 10 == 0:
                    samples.append(dict(cycle=index + 1, **metrics(server.pid)))
            time.sleep(1)
            end = metrics(server.pid)
            samples.append(dict(cycle=args.cycles, settled=True, **end))
            report['churn_seconds'] = time.monotonic() - start
            report['rss_growth_bytes'] = end['rss_bytes'] - baseline['rss_bytes']
            report['fd_growth'] = end['fds'] - baseline['fds']
            ordered = sorted(latencies)
            report['ipc'] = {'requests': len(ordered), 'median_ms': ordered[len(ordered)//2] * 1000,
                             'p95_ms': ordered[int((len(ordered)-1)*0.95)] * 1000,
                             'max_ms': ordered[-1] * 1000}
            assert end['fds'] <= baseline['fds'] + 2, 'persistent descriptor growth after cleanup'
            report['passed'] = True
            print(json.dumps({k: v for k, v in report.items() if k != 'samples'}, indent=2))
    finally:
        for process in reversed(processes):
            if process.poll() is None:
                try:
                    os.killpg(process.pid, signal.SIGTERM)
                    process.wait(timeout=5)
                except subprocess.TimeoutExpired:
                    os.killpg(process.pid, signal.SIGKILL)
                    process.wait(timeout=5)
                except ProcessLookupError:
                    pass
        for log in logs:
            log.close()
        (args.output / 'metrics.json').write_text(json.dumps(report, indent=2) + '\n')


if __name__ == '__main__':
    main()
