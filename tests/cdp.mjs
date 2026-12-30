// Talks to a page the way the browser's developer tools do. Needs nothing but Node itself.

/** Waits until `check` gives something truthy, and returns that. */
export async function until(what, check, seconds = 10) {
  let last;
  for (const end = Date.now() + seconds * 1000; Date.now() < end; await new Promise(go => setTimeout(go, 50))) {
    try {
      last = await check();
      if (last) return last;
    } catch (error) {
      last = error;
    }
  }
  throw new Error(`waited ${seconds} s for ${what}, last saw: ${last instanceof Error ? last.message : JSON.stringify(last)}`);
}

/** Every page that is open, small windows included. */
export async function pages(port) {
  const all = await (await fetch(`http://127.0.0.1:${port}/json/list`)).json();
  return all.filter(({ type }) => type === 'page');
}

/** Connects to the page whose address starts with `address`. */
export async function connect(port, address, seconds = 30) {
  const open = async () => (await pages(port)).find(({ url }) => url.startsWith(address));
  const { webSocketDebuggerUrl } = await until(`a page at ${address}`, open, seconds);
  return attach(webSocketDebuggerUrl);
}

/** Connects to a page by the address of its debugging socket. */
export async function attach(url) {
  const socket = new WebSocket(url);
  await new Promise((open, fail) => Object.assign(socket, { onopen: open, onerror: () => fail(new Error('no connection')) }));

  let count = 0;
  const waiting = new Map();
  const listeners = {};
  const drop = () => waiting.forEach(({ fail }) => fail(new Error('the page is gone')));
  socket.onclose = drop;
  socket.onmessage = ({ data }) => {
    const { id, result, error, method, params } = JSON.parse(data);
    if (method) listeners[method]?.(params);
    const { done, fail } = waiting.get(id) ?? {};
    waiting.delete(id);
    if (error) fail?.(new Error(error.message));
    else done?.(result);
  };
  const call = (method, params = {}) => new Promise((done, fail) => {
    const late = setTimeout(() => fail(new Error(`no answer to ${method}`)), 15_000);
    const settle = act => value => { clearTimeout(late); act(value); };
    waiting.set(++count, { done: settle(done), fail: settle(fail) });
    if (socket.readyState === WebSocket.OPEN) socket.send(JSON.stringify({ id: count, method, params }));
    else drop();
  });

  return {
    call,
    /** Runs a line of JavaScript or a function in the page and returns its result. */
    async run(code, { click = false } = {}) {
      const expression = typeof code === 'function' ? `(${code})()` : code;
      const options = { awaitPromise: true, returnByValue: true, userGesture: click };
      const { result, exceptionDetails } = await call('Runtime.evaluate', { expression, ...options });
      if (exceptionDetails) throw new Error(exceptionDetails.exception?.description ?? exceptionDetails.text);
      return result.value;
    },
    /** From now on, answers every request that starts with `address` with this page. */
    async serve(address, html) {
      const body = Buffer.from(html).toString('base64');
      const responseHeaders = [{ name: 'Content-Type', value: 'text/html; charset=utf-8' }];
      listeners['Fetch.requestPaused'] = ({ requestId }) =>
        call('Fetch.fulfillRequest', { requestId, responseCode: 200, responseHeaders, body }).catch(() => {});
      await call('Fetch.enable', { patterns: [{ urlPattern: `${address}*` }] });
    },
    close: () => socket.close(),
  };
}
