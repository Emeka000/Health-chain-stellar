## Summary

<!-- What does this PR change, and why? -->

## Related issue

<!-- e.g. Closes #123 -->

## Changes

<!-- List the main changes. -->

## Before you open a PR

- [ ] Required CI is green: the **Contracts CI/CD** and **Backend CI** workflows pass on this PR. Do not merge while either required status check is red or still pending — a check that is already red on `main` is not a reason to merge another red PR.
- [ ] Contracts compile workspace-wide, including tests and other targets: `cd lifebank-soroban && cargo check --workspace --all-targets`
- [ ] Backend type-checks: `cd backend && npx tsc --noEmit`
- [ ] Tests pass: backend `cd backend && npm run test`; lifebank contracts `cd lifebank-soroban && cargo test --workspace`; legacy contracts `cd contracts && cargo test` (if modified)
- [ ] Linting passes (check-only, no rewrites): backend `cd backend && npm run lint:check`; contracts `cd lifebank-soroban && cargo clippy --all-targets --all-features`
- [ ] Frontend type checking passes: `cd frontend/health-chain && npx tsc --noEmit`
- [ ] Every new or renamed Soroban contract function name is at most 32 characters long (Soroban's function-name limit).
- [ ] `#[contracttype]` mirror structs are kept in sync: if a mirrored struct changes, every mirrored definition is updated with the same fields, in the same order, with the same types.
- [ ] No placeholder or truncated files are committed: `git diff --cached | grep -nE 'PLACEHOLDER|… truncated [0-9]+ chars …'` returns no matches in code or data files (mentions of these markers in this checklist and the PR template, which document the rule, are expected). Never commit a file containing `PLACEHOLDER` or a `… truncated N chars …` marker instead of its real contents.
- [ ] New features have accompanying tests.
- [ ] Database schema changes include migration files (see [Writing a Migration](backend/MIGRATION_POLICY.md#writing-a-migration)).
- [ ] Commit messages follow the conventional format.
- [ ] PR description explains what changed and why, and references the related issue.

## Test evidence

<!-- Paste the commands you ran and their results, and link the green
     Contracts CI/CD and Backend CI runs for this PR. -->
