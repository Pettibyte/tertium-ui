# Approval list

This sample uses shared A2UI screens and Rust controllers. Its verifier and approval records are fixtures. Do not enter a real password.

## Try the routes

1. Open **Navigation**, then select **Approvals**.
2. Select **Approve laptop purchase**. The app opens **Sign in**.
3. Enter `demo` and select **Continue**. The detail shows `Request ID: laptop-42`.
4. Go Back. The list opens without an extra stop at sign-in.
5. Select **Use list as start page**, then visit `/`. The app opens the saved list.
6. Visit `/approvals/travel-17` directly. The link takes priority over the saved list.

After sign-in, `/approvals/missing` shows **Access denied**. A path such as `/not-a-route` shows **Page not found**.

## Filter the list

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

The script builds the sample in a temporary project. It checks routing, access, list states, storage, and lifecycle in Chromium and Firefox. It also checks the sign-in preview in Chromium. It uses ports `4374` and `3000`. Set `APPROVAL_TEST_PORT` to change the first port.

The [screenshots](screenshots/) show the drawer, list, failed sign-in, allowed detail, and denial. To capture them again, run:

```sh
APPROVAL_SCREENSHOTS=samples/approval-list/screenshots node hosts/web/tests/approval-list.mjs
```

## Screen reader check

1. Turn on a screen reader and open the sample.
2. Open the drawer and check its name and the order of the links.
3. Close the drawer. Check that focus returns to the button.
4. Use the drawer to open **Approvals**. Check that focus moves to the list page.
5. Enter `retry` in **Filter**.
6. Activate **Refresh**. Check that the screen reader announces “Could not load approvals. Select Refresh to retry.”
7. Activate **Refresh** again. Check that the travel request appears.

The browser tests check focus and live region markup. They do not check what a screen reader announces.
