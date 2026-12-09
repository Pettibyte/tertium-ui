# Approval list

This sample uses a Rust-seeded public page and a shared A2UI screen. The fixture uses a timer and does not make HTTP requests.

| Filter | Fixture result |
| --- | --- |
| Blank | Laptop purchase and travel request |
| `laptop` or `travel` | The matching approval |
| `empty` | No approvals |
| `retry` | An error on the first attempt; the travel request on retry |
| `slow` | Office supplies after two seconds |

Select **Refresh** to request rows for the current filter. You can edit the filter while the request runs. The result does not change the draft.

Select **Save filter** to keep the filter across reloads. **Forget saved filter** deletes the saved value but does not change the current draft.

## Run the sample and its tests

Build the CLI from the repository root:

```sh
cargo build -p tertium-cli
```

From `samples/approval-list`, check the app and run the Rust test:

```sh
../../target/debug/ttm check
cargo test --lib
```

Run `../../target/debug/ttm dev web` in the same directory to preview the sample.

After installing the Web host dependencies and Playwright browsers, run this command from the repository root:

```sh
node hosts/web/tests/approval-list.mjs
```

The script builds the sample in a temporary project and tests it in Chromium and Firefox. It uses port `4374` by default. Set `APPROVAL_TEST_PORT` if that port is in use.

## Screen reader check

1. Turn on a screen reader and open the sample.
2. Enter `retry` in **Filter**.
3. Activate **Refresh**.
4. Check that the screen reader announces “Could not load approvals. Select Refresh to retry.”
5. Activate **Refresh** again.
6. Check that the travel request appears.

The browser tests check the live region markup. They do not confirm that a screen reader announces the message.
