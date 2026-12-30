// Runs inside Spotify's web player, before the page's own scripts.
//
// The page already tells Windows which song is on and which media keys work, through the browser's
// standard Media Session API. This script overhears that, passes it to the app, and presses those
// same buttons when you click the mini player. It also loads the song's cover, to show it there. That
// is all it does: it does not read your account, cookies or typing, it adds nothing to the page, and
// it blocks nothing (ads included).
(() => {
  'use strict';
  const app = window.chrome?.webview;
  if (!app || window !== window.top || location.origin !== 'https://open.spotify.com') return;

  const SEP = '\x1f';
  const { fetch } = window;
  const buttons = new Map(); // media key -> the page's own handler for it
  let player = null; // the element that plays the music
  let track = null; // the page's description of the song
  let shown = false; // what the mini player shows: playing or not
  let pressed = false; // you just pressed play or pause there
  let artSize = 64;
  let artShown = '';
  let lastSaid = '';
  let queued = false;

  const clean = text => Array.from(String(text ?? '').replace(/[\x00-\x1f\x7f]/g, ' ')).slice(0, 200).join('');
  const has = button => (buttons.has(button) ? 1 : 0);
  const playing = () => player !== null && !player.paused && !player.ended;

  const report = () => {
    queued = pressed = false;
    shown = playing();
    const said = ['track', shown ? 1 : 0, has('previoustrack'), has('nexttrack'), clean(track?.title), clean(track?.artist || track?.album)].join(SEP);
    if (said !== lastSaid) app.postMessage((lastSaid = said));
    showArt();
  };
  const changed = () => {
    if (queued) return;
    queued = true;
    // Between two songs the player stops for a moment. That is no pause, unless it lasts or you just did something.
    const yours = pressed || navigator.userActivation.isActive;
    if (shown && !playing() && !yours) setTimeout(report, 500);
    else queueMicrotask(report);
  };

  // The cover is decoded here, inside the browser's sandbox. The app only ever receives plain pixels.
  const shrink = async (url, size) => {
    const file = await fetch(url, { credentials: 'omit', referrerPolicy: 'no-referrer' });
    const image = await createImageBitmap(await file.blob());
    const scale = size / Math.max(image.width, image.height);
    const width = image.width * scale;
    const height = image.height * scale;
    const canvas = new OffscreenCanvas(size, size).getContext('2d');
    canvas.imageSmoothingQuality = 'high';
    canvas.drawImage(image, (size - width) / 2, (size - height) / 2, width, height);
    const bytes = canvas.getImageData(0, 0, size, size).data;
    let text = '';
    for (let i = 0; i < bytes.length; i += 8192) text += String.fromCharCode(...bytes.subarray(i, i + 8192));
    return btoa(text);
  };
  const showArt = async () => {
    const size = artSize;
    const width = image => parseInt(image.sizes, 10) || 0;
    const images = [...(track?.artwork ?? [])].sort((a, b) => width(a) - width(b));
    const url = (images.find(image => width(image) >= size) ?? images.at(-1))?.src ?? '';
    const wanted = `${size} ${url}`;
    if (wanted === artShown) return;
    artShown = wanted;
    let pixels = '';
    try {
      if (url) pixels = await shrink(url, size);
    } catch {
      // No cover, then. The mini player shows its own picture instead.
    }
    if (wanted === artShown) app.postMessage(['art', size, pixels].join(SEP));
  };

  const session = MediaSession.prototype;
  const setActionHandler = session.setActionHandler;
  session.setActionHandler = function (button, handler) {
    setActionHandler.call(this, button, handler);
    if (handler) buttons.set(button, handler);
    else buttons.delete(button);
    changed();
  };
  const metadata = Object.getOwnPropertyDescriptor(session, 'metadata');
  Object.defineProperty(session, 'metadata', {
    ...metadata,
    set(value) {
      metadata.set.call(this, value);
      track = value;
      changed();
    },
  });

  const media = HTMLMediaElement.prototype;
  const play = media.play;
  media.play = function () {
    // Silent previews play next to the song. They are not the song. Some are muted, others have volume 0. The page's own
    // mute button sets the song to volume 0 as well, so such an element counts only while nothing else is playing.
    if (player !== this && !this.muted && (this.volume > 0 || !playing())) {
      player = this;
      for (const event of ['play', 'pause', 'ended', 'emptied']) this.addEventListener(event, changed);
    }
    return play.call(this);
  };

  const press = button => buttons.get(button)?.({ action: button });
  app.addEventListener('message', ({ data }) => {
    const [wish, value] = String(data).split(SEP);
    if (wish === 'toggle') {
      pressed = true;
      press(shown ? 'pause' : 'play');
    } else if (wish === 'previous') press('previoustrack');
    else if (wish === 'next') press('nexttrack');
    else if (wish === 'art' && value >= 16 && value <= 256) {
      artSize = Math.round(value);
      lastSaid = artShown = '';
      changed();
    }
  });
})();
