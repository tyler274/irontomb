"""One fixed-origin HTTPS read. Never forward a redirect or emit diagnostics."""
import http.client
import json
import os
import sys
import time


def read():
    key = os.environ.get('LINEAR_API_KEY', '')
    if not key or not key.isprintable() or os.environ.get('CI'):
        return {'status': 401}
    conn = http.client.HTTPSConnection('api.linear.app', timeout=30)
    conn.request('POST', '/graphql', sys.stdin.buffer.read(), {
        'Authorization': key, 'Content-Type': 'application/json'})
    response = conn.getresponse()
    result = {'status': response.status}
    retry = response.getheader('Retry-After', '')
    if retry.isdigit():
        result['delay'] = min(61, int(retry))
    for key, value in response.getheaders():
        if key.lower().startswith('x-ratelimit-') and key.lower().endswith('-reset') and value.isdigit():
            remaining = response.getheader(key[:-5] + 'Remaining')
            if remaining == '0':
                result['delay'] = max(result.get('delay', 0), min(61, 1 + int(value) // 1000 - int(time.time())))
    if response.status in (200, 400):
        body = response.read(16 * 1024 * 1024 + 1)
        if len(body) > 16 * 1024 * 1024:
            return {'status': 413}
        # A bounded HTTPResponse.read can return a short body without raising.
        declared = response.getheader('Content-Length')
        if declared is not None and len(body) != int(declared):
            raise http.client.IncompleteRead(body)
        result['body'] = json.loads(body)
    return result


try:
    print(json.dumps(read(), allow_nan=False))
except Exception:
    sys.exit(1)
