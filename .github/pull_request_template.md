## Summary

<!-- What does this PR change and why? Link the issue: Closes #123 -->

## Before you open a PR

Please confirm every item below. These mirror the checklist in [`CONTRIBUTING.md`](../CONTRIBUTING.md).

- [ ] **Required CI workflows are green.** Both the **Contracts** and **Backend** workflows must pass on this PR before merge. Do not merge while either is red.
- [ ] **Contracts compile workspace-wide:** `cd lifebank-soroban && cargo check --workspace --all-targets`
- [ ] **Backend type-checks:** `cd backend && npx tsc --noEmit`
- [ ] **Tests pass:** `npm run test` (and any package-specific test suites touched by this change)
- [ ] **Soroban function names are ≤ 32 characters.** Every `pub fn` exported from a `#[contractimpl]` block must respect Soroban's 32-character symbol limit.
- [ ] **`#[contracttype]` mirror structs are in sync.** Any change to a contract type is reflected in its mirror struct(s) and vice versa.
- [ ] **No placeholder or truncated files are committed.** Search the diff for `PLACEHOLDER` and `… truncated` / `truncated N chars` markers and remove them.

## Notes for reviewers

<!-- Anything reviewers should pay special attention to, known limitations, follow-ups -->
