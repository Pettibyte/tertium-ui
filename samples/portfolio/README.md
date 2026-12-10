# Portfolio

This Milestone 5 sample uses fixture holdings and daily portfolio values. It does not connect to a financial service or store the review note.

- Open a holding from the table or from a summary card. **Remove holding** hides that row until you leave or reload the page.
- Select a date range. The plot, summary, and list use the same values. February has no observations.
- Type a short review note and select **Check note**. Select **Deutsch**, then **Apply language**, to translate the current error and formatted values without replacing the draft.

The sample uses the Basic and Tertium catalogs. Its inline theme uses the browser preference, compact spacing, and a 1.25 text scale. It has no sample CSS or HTML.

## Run

From the repository root, build the CLI. Then start the preview from `samples/portfolio`:

```sh
cargo build -p tertium-cli
cd samples/portfolio
../../target/debug/ttm dev web
```

To run the Rust tests, first generate the contracts with `../../target/debug/ttm check` from the sample directory. Then run `cargo test`.

## Browser checks and screenshots

Install the Web host's Node dependencies and the Playwright Chromium and Firefox browsers, or use the repository devcontainer. From the repository root, run:

```sh
PORTFOLIO_SCREENSHOTS="$PWD/samples/portfolio/screenshots" node hosts/web/tests/portfolio.mjs
```

The script builds a copy outside the checkout without modifying the generated host. It tests system, forced light, and forced dark modes in both browsers. Omit `PORTFOLIO_SCREENSHOTS` to run without saving screenshots.

The browser checks cover keyboard interaction, focus, accessible names, live-region markup, and reading visibility in the accessibility tree. Manual screen-reader checks for reading order, error announcements, and German pronunciation remain open. Native targets are not covered by this sample's Web checks.
