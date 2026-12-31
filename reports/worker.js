// Takes a bug report from Lampkey and posts it as an issue on GitHub, so that nobody needs an account to report one.
// A Cloudflare Worker, since the app cannot do it: its source is open, and so would be any key inside it.
// README.md says how to set it up. `node --test` in this folder tests it.
import { DurableObject } from "cloudflare:workers";

import { handle, take } from "./report.js";

export default {
  fetch: (request, env) => handle(request, env, { fetch, now: Date.now }),
};

// One for all reports, so that it counts right.
export class Counter extends DurableObject {
  async take(sender) {
    const { ok, state } = take(await this.ctx.storage.get("day"), sender, Date.now());
    if (ok) await this.ctx.storage.put("day", state);
    return ok;
  }
}
