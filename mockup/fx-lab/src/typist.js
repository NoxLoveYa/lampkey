'use strict';
// Typing that plays a reactive card by itself: words of a few letters, a space after each, a breath between
// them, now and then a held key.

function createTypist(layout) {
  const letters = layout.keys.flatMap((k, i) => (k.id.startsWith('Key') ? [i] : []));
  const space = layout.keys.findIndex((k) => k.id === 'Space' || k.id === 'Space.1');
  const between = (from, to) => from + Math.random() * (to - from);
  const any = () => letters[Math.floor(Math.random() * letters.length)] ?? 0;
  let queue = [];
  let end = 100; // ms: the first press comes at once

  function tap(key, held, after) {
    queue.push({ at: end, key, down: true }, { at: end + held, key, down: false });
    end += after;
  }

  function word() {
    if (Math.random() < 0.15) tap(any(), between(600, 1200), between(1400, 2000));
    const length = Math.floor(between(2, 7));
    for (let i = 0; i < length; i++) tap(any(), between(50, 130), between(90, 220));
    if (space >= 0) tap(space, between(60, 140), 0);
    end += between(500, 1600);
  }

  // The presses and releases due by `ms`, in order.
  return (ms) => {
    // After a rest (the card was paused or typed on) go on from now, not with what was missed.
    if (ms - end > 1000) {
      queue = [];
      end = ms;
    }
    while (end <= ms + 500) word();
    queue.sort((a, b) => a.at - b.at);
    const later = queue.findIndex((e) => e.at > ms);
    return queue.splice(0, later < 0 ? queue.length : later);
  };
}
