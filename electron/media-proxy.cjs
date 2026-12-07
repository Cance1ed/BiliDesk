const { isMediaUrl } = require('./core.cjs');
const { UA } = require('./bilibili.cjs');

// Keep the same byte range when switching CDN mirrors; validate every redirect too.
async function fetchMedia(urls, request, fetcher) {
  let status = 502;
  const headers = { Referer: 'https://www.bilibili.com/', 'User-Agent': UA };
  const range = request.headers.get('range');
  if (range) headers.Range = range;
  for (const candidate of [...new Set(urls)]) {
    let url = candidate;
    try {
      for (let i = 0; i < 4; i++) {
        request.signal.throwIfAborted();
        if (!isMediaUrl(url)) break;
        const response = await fetcher(url, { headers, redirect: 'manual', signal: request.signal });
        if (response.status >= 300 && response.status < 400 && response.headers.get('location')) {
          await response.body?.cancel();
          url = new URL(response.headers.get('location'), url).href;
          continue;
        }
        if (!response.ok) {
          status = response.status;
          await response.body?.cancel();
          break;
        }
        const outputHeaders = new Headers();
        for (const h of ['content-type', 'content-length', 'content-range', 'accept-ranges'])
          if (response.headers.has(h)) outputHeaders.set(h, response.headers.get(h));
        outputHeaders.set('Access-Control-Allow-Origin', '*');
        return new Response(response.body, { status: response.status, headers: outputHeaders });
      }
    } catch {
      request.signal.throwIfAborted();
    }
  }
  return new Response('Media unavailable', { status });
}

module.exports = { fetchMedia };
