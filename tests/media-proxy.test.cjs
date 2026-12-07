const test = require('node:test');
const assert = require('node:assert/strict');
const { fetchMedia } = require('../electron/media-proxy.cjs');
const primary = 'https://primary.bilivideo.com/video';
const backup = 'https://backup.bilivideo.com/video';
const request = (signal) =>
  new Request('https://fixture.test/video', { headers: { Range: 'bytes=10-19' }, signal });

for (const failure of ['network', 403, 404, 503]) {
  test(`media retries a backup after ${failure}, preserving range and media headers`, async () => {
    const seen = [];
    const input = request();
    const response = await fetchMedia([primary, backup], input, async (url, options) => {
      seen.push(url);
      assert.equal(options.headers.Range, 'bytes=10-19');
      assert.equal(options.headers.Referer, 'https://www.bilibili.com/');
      assert.equal(options.redirect, 'manual');
      assert.equal(options.signal, input.signal);
      if (url === primary) {
        if (failure === 'network') throw new TypeError('fetch failed');
        return new Response('Unavailable', { status: failure });
      }
      return new Response('0123456789', {
        status: 206,
        headers: {
          'Content-Type': 'video/mp4',
          'Content-Length': '10',
          'Content-Range': 'bytes 10-19/100',
          'Accept-Ranges': 'bytes',
          'Set-Cookie': 'not-forwarded=1',
        },
      });
    });
    assert.deepEqual(seen, [primary, backup]);
    assert.equal(response.status, 206);
    assert.equal(await response.text(), '0123456789');
    assert.equal(response.headers.get('content-range'), 'bytes 10-19/100');
    assert.equal(response.headers.get('content-length'), '10');
    assert.equal(response.headers.get('content-type'), 'video/mp4');
    assert.equal(response.headers.get('accept-ranges'), 'bytes');
    assert.equal(response.headers.get('set-cookie'), null);
  });
}

test('successful primary does not fetch a backup', async () => {
  const seen = [];
  const response = await fetchMedia([primary, backup], request(), async (url) => {
    seen.push(url);
    return new Response('video');
  });
  assert.equal(await response.text(), 'video');
  assert.deepEqual(seen, [primary]);
});

test('untrusted candidates and redirects are never fetched', async () => {
  const seen = [];
  const response = await fetchMedia(
    ['https://localhost/private', primary, backup],
    request(),
    async (url) => {
      seen.push(url);
      if (url === primary)
        return new Response(null, { status: 302, headers: { Location: 'https://localhost/private' } });
      return new Response('video');
    },
  );
  assert.equal(await response.text(), 'video');
  assert.deepEqual(seen, [primary, backup]);
});

test('redirect loops are bounded and the next mirror is tried', async () => {
  const seen = [];
  const response = await fetchMedia([primary, backup], request(), async (url) => {
    seen.push(url);
    return url === primary
      ? new Response(null, { status: 302, headers: { Location: primary } })
      : new Response('video');
  });
  assert.equal(await response.text(), 'video');
  assert.deepEqual(seen, [primary, primary, primary, primary, backup]);
});

test('all unavailable mirrors return a failure rather than empty successful media', async () => {
  const response = await fetchMedia(
    [primary, backup],
    request(),
    async () => new Response(null, { status: 403 }),
  );
  assert.equal(response.status, 403);
  assert.equal(response.ok, false);
});

test('cancelling playback does not start another mirror request', async () => {
  const controller = new AbortController();
  const seen = [];
  await assert.rejects(
    fetchMedia([primary, backup], request(controller.signal), async (url) => {
      seen.push(url);
      controller.abort();
      throw new DOMException('Cancelled', 'AbortError');
    }),
    { name: 'AbortError' },
  );
  assert.deepEqual(seen, [primary]);
});
