# alt workbench

The new server workbench uses the versioned `@golia/ui` archive in `vendor/`. The archive contains the shared sentori components, source, type declarations and licenses; its recorded identity is in `vendor/golia-ui.json`. Building does not require a private package registry or another repository checkout.

```sh
bun install --frozen-lockfile
bun run check
bun run build
```

API calls use the same origin and server sessions. Browser credentials are not stored in local storage. A lost mutation response remains unconfirmed and is never automatically replayed.

Every page has a path of its own (`/repos`, `/{repository}`, `/{repository}/files/{ref}/{path}`, `/{repository}/commits/{ref or commit}`, `/settings/{page}`, ...), and `alt-server` answers each of them with the document of the bundle. The addresses of the earlier workbench (`#document=...`, `#settings/...`, `#account/...`) are still read and lead to the page that took their place. The router, the Markdown renderer, the syntax colouring and the rendering of changes are modules of this directory (`src/router`, `src/markdown`, `src/highlight`, `src/diff`), each with its unit tests; there is no dependency for any of them.

This directory is under active server integration. The existing `frontend/` product and repository-browser site remains a separate application until migration is accepted.

The real-browser acceptance script runs against the live dual-client task fixture,
with the production build served by `alt-server` and real PostgreSQL. Install the
matching Playwright Chromium with `node node_modules/playwright-core/cli.js install
chromium`, then provide absolute `ALT_WORKBENCH_ASSETS` and
`ALT_WORKBENCH_ACCEPTANCE` paths to the scoped `task_remote::two_clients_continue`
integration test. `ALT_WORKBENCH_REPORT` selects the output directory for results
and screenshots. This fixture creates isolated accounts and data and does not
connect to a production instance.

`ALT_WORKBENCH_SHOTS` names a directory for the pictures of each page the
acceptances take in both themes at 1440, 1920 and 390 wide; without it they are
kept beside the report.

The settings pages have an acceptance of their own, `scripts/settings-acceptance.mjs`.
Provide its absolute path as `ALT_WORKBENCH_SETTINGS`, with `ALT_WORKBENCH_ASSETS`,
to the `task_remote::settings::` integration test of `alt-cli`: it makes the
accounts, runs the script twice against the live service, and between the two
runs makes the saved session's proof of identity older than counts, so that the
second run meets the confirmation dialog.
