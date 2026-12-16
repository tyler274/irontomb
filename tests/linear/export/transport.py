"""Exercise the embedded HTTPS adapter without opening a socket."""
from http.client import HTTPResponse
import io
import json
import os
from pathlib import Path
import runpy
from unittest.mock import patch

source = Path(__file__).resolve().parents[3] / 'crates/linear-export/src/transport.py'


def simulate(status, headers, payload=b''):
    with (patch.dict(os.environ, {'LINEAR_API_KEY': 'synthetic-only'}, clear=True),
          patch('http.client.HTTPSConnection') as https,
          patch('time.time', return_value=100),
          patch('sys.stdin', buffer=io.BytesIO(b'{}')),
          patch('sys.stdout', new_callable=io.StringIO) as output):
        conn = https.return_value
        head = f'HTTP/1.1 {status} Synthetic\r\n' + ''.join(
            f'{k}: {v}\r\n' for k, v in headers.items())
        conn.sock.makefile.return_value = io.BytesIO((head + '\r\n').encode() + payload)
        reply = HTTPResponse(conn.sock)
        reply.begin()
        conn.getresponse.return_value = reply
        with reply:
            runpy.run_path(str(source))
        https.assert_called_once_with('api.linear.app', timeout=30)
        conn.request.assert_called_once_with('POST', '/graphql', b'{}', {
            'Authorization': 'synthetic-only', 'Content-Type': 'application/json'})
        assert 'synthetic-only' not in output.getvalue()
        return json.loads(output.getvalue())


assert simulate(429, {'Retry-After': '7'}) == {'status': 429, 'delay': 7}
assert simulate(429, {'X-RateLimit-Requests-Remaining': '0',
                      'X-RateLimit-Requests-Reset': '112000'})['delay'] == 13
assert simulate(302, {'Location': 'https://invalid.example/'}) == {'status': 302}
assert simulate(403, {}, b'synthetic-only') == {'status': 403}
assert simulate(400, {}, b'{"errors":[]}')['body'] == {'errors': []}
body = b'{"data":{}}'
assert simulate(200, {'Content-Length': '11'}, body)['body'] == {'data': {}}
assert simulate(200, {}, b' ' * (16 * 1024 * 1024) + body) == {'status': 413}
try:
    simulate(200, {'Content-Length': '700'}, body)
except SystemExit as exc:
    assert exc.code == 1
else:
    raise AssertionError('accepted truncated HTTP response')
