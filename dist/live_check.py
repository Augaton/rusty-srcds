"""Starts the server of a release package and checks that it boots, changes map, restarts and stops.

usage: live_check.py <windows.zip | linux.zip> <empty folder>

The game content is downloaded from Steam into the folder on the first start.
"""
import os, re, socket, struct, subprocess, sys, time, zipfile

PORT = 27990
ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
package, work = [os.path.abspath(a) for a in sys.argv[1:3]]
exe = os.path.join(work, 'srcds_win64.exe' if os.name == 'nt' else 'lemni_srcds')
log_path = os.path.join(work, 'live_check.log')


def query(packet):
    with socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as s:
        s.settimeout(1)
        try:
            s.sendto(packet, ('127.0.0.1', PORT))
            return s.recv(4096)
        except OSError:
            return b''


def info():
    ask = b'\xff\xff\xff\xffTSource Engine Query\0'
    reply = query(ask)
    return query(ask + reply[5:9]) if reply[4:5] == b'A' else reply


def rcon(command):
    out = b''
    with socket.create_connection(('127.0.0.1', PORT), 5) as s:
        s.settimeout(1.5)
        for kind, text in ((3, b'test'), (2, command.encode())):
            body = struct.pack('<ii', 1, kind) + text + b'\0\0'
            s.sendall(struct.pack('<i', len(body)) + body)
            time.sleep(0.3)
        try:
            while data := s.recv(65536):
                out += data
        except OSError:
            pass
    return out.decode('utf-8', 'replace')


def log():
    with open(log_path, encoding='utf-8', errors='replace') as f:
        return re.sub(r'\x1b\[[0-9;]*m', '', f.read())


def wait(what, condition, seconds, server=None):
    start = time.time()
    while time.time() - start < seconds:
        if condition():
            print(f'ok: {what} ({time.time() - start:.0f} s)', flush=True)
            return
        if server and server.poll() is not None:
            break
        time.sleep(0.5)
    print(log()[-4000:])
    sys.exit(f'FAILED: {what}')


def main():
    version = re.search(r'^version = "(.+)"$', open(os.path.join(ROOT, 'Cargo.toml'), encoding='utf-8').read(), re.M).group(1)
    os.makedirs(work, exist_ok=True)
    with zipfile.ZipFile(package) as z:
        z.extractall(work)
    if os.name != 'nt':
        os.chmod(exe, 0o755)
    args = [exe, '-console', '-ip', '127.0.0.1', '-port', str(PORT), '-insecure', '+sv_lan', '1', '+rcon_password', 'test', '+maxplayers', '4', '+gamemode', 'sandbox', '+map', 'gm_construct']
    with open(log_path, 'wb') as out:
        server = subprocess.Popen(args, cwd=work, stdin=subprocess.PIPE, stdout=out, stderr=subprocess.STDOUT, env=dict(os.environ, LEMNI_NO_UPDATE='1'))
    try:
        wait('content installed and server started', lambda: b'gm_construct' in info(), 1500, server)
        wait(f'version {version}', lambda: f'Rusty SRCDS {version}' in rcon('rusty -v'), 5, server)
        rcon('changelevel gm_flatgrass')
        wait('map change', lambda: b'gm_flatgrass' in info(), 60, server)
        rcon('_restart')
        wait('restart', lambda: log().count(f'Rusty SRCDS {version}  |') == 2 and b'gm_construct' in info(), 90, server)
        rcon('quit')
        wait('clean stop', lambda: server.poll() == 0, 30)
    finally:
        if server.poll() is None:
            server.kill()


if __name__ == '__main__':
    main()
