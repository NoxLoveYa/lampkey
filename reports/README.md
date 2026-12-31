# The relay for bug reports

"Report a bug" and "Go back" in Lampkey send the report here, and this posts it as an issue with the label `bug`. So nobody needs a GitHub account to report one. It is a [Cloudflare Worker](https://developers.cloudflare.com/workers/); the free plan is enough.

The app can't post by itself: its source is open, so a key inside it would be everyone's.

## Set it up, once

1. **A GitHub App**, which posts the issues under its own name, so that you are told of them. [This link](https://github.com/settings/apps/new?name=Lampkey%20reports&url=https%3A%2F%2Fgithub.com%2FNoxLoveYa%2Flampkey&public=false&webhook_active=false&issues=write) opens the form filled in: webhook off, private, and one permission, Issues, read and write. Press Create.
   - Note the App ID. Generate a private key: a `.pem` file is downloaded.
   - Install App, only on `lampkey`. The number at the end of the address of the page you land on is the installation ID.
2. **The worker**, in this folder, with [Node](https://nodejs.org) and a Cloudflare account:

   ```
   npx wrangler@4 login
   npx wrangler@4 deploy
   npx wrangler@4 secret put GITHUB_APP_ID
   npx wrangler@4 secret put GITHUB_INSTALLATION_ID
   Get-Content -Raw <the .pem file> | npx wrangler@4 secret put GITHUB_APP_KEY
   ```

   Then delete the `.pem` file. A lost key is replaced by a new one on the page of the GitHub App.
3. **The app**: put the address that `deploy` printed, with `/report` at its end, into `OWNERS_RELAY` in `crates/gui/src/update/report.rs`. Until then the app opens the report on GitHub, filled in, and the user posts it.

To see it work, send one from PowerShell. It prints `posted`, and the issue is there:

```
Invoke-RestMethod -Method Post -ContentType application/json -Uri <the address>/report -Body '{"kind":"Other","words":"A test of the relay.","keyboard":"none","version":"0.0.0","system":"none"}'
```

To stop all reports, delete the worker. The app then opens GitHub again.

## What it does

- Takes `POST /report` with the fields that `report.js` lists, nothing longer or other than that.
- Posts the words as a block of code, so nothing in them is a link, a picture or a mention.
- Takes 5 reports a day from one address and 100 a day in all (`A_DAY_EACH`, `A_DAY_ALL`).
- Keeps no address and no report. For the count it keeps a hash of the day and the address, which the first report of another day replaces.

`node --test` in this folder tests it, without a network.
