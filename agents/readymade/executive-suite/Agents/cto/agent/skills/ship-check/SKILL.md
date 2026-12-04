---
name: ship-check
description: Check a change before it's committed: tests pass, the diff is reviewed, and nothing secret is in it.
---

# Ship Check

1. Run the project's build and tests, and fix what fails.
2. Read the whole diff as a reviewer would.
3. Check that no secret, key or customer data is in the diff.
4. Commit with a message that says what changed and why.
