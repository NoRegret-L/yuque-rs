import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import { createServer } from 'node:http';
import { runInNewContext } from 'node:vm';

const source = await readFile(new URL('../crates/yuque-core/src/probe.js', import.meta.url), 'utf8');

test('production probe against local HTTP fixtures', async () => {
  let fixture;
  const server = createServer((req, res) => {
    assert.equal(req.url, '/api/mine');
    assert.equal(req.method, 'GET');
    assert.equal(req.headers.accept, 'application/json');
    res.writeHead(fixture.status, fixture.headers ?? {'Content-Type':'application/json'});
    res.end(fixture.body ?? '');
  });
  await new Promise(resolve => server.listen(0, '127.0.0.1', resolve));
  const base = 'http://127.0.0.1:' + server.address().port;
  const execute = (origin = 'https://www.yuque.com', transport = fetch) => runInNewContext(source, {
    location: {origin},
    fetch: (path, options) => {
      assert.equal(path, '/api/mine');
      assert.equal(options.credentials, 'same-origin');
      assert.equal(options.cache, 'no-store');
      assert.equal(options.redirect, 'error');
      return transport(base + path, options);
    },
  })();
  try {
    for (const [name, status, body, expected] of [
      ['identity', 200, '{"data":{"id":42,"login":"fixture"}}', 1],
      ['unauthorized', 401, '{}', 2],
      ['forbidden', 403, '{}', 0],
      ['server failure', 500, '{}', 0],
      ['empty list', 200, '{"data":[]}', 0],
      ['missing id', 200, '{"data":{"login":"fixture"}}', 0],
      ['invalid id', 200, '{"data":{"id":0,"login":"fixture"}}', 0],
      ['empty login', 200, '{"data":{"id":42,"login":" "}}', 0],
      ['generic success', 200, '{"success":true}', 0],
      ['malformed', 200, '{', 0],
      ['HTML', 200, '<html>login</html>', 0],
    ]) {
      fixture = {status, body};
      assert.equal(await execute(), expected, name);
    }
    fixture = {status:302, headers:{Location:'/login'}};
    assert.equal(await execute(), 0, 'redirect');
    assert.equal(await execute('https://example.invalid', () => {
      assert.fail('wrong origin must not fetch');
    }), 0);
    assert.equal(await execute(undefined, async () => {throw new Error('offline');}), 0);
  } finally {
    await new Promise(resolve => server.close(resolve));
  }
});
