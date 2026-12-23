#!/usr/bin/env bash
# Add the `Contracts CI (required)` job to the required status checks of a
# protected branch, so a PR that breaks contract compilation or tests cannot
# be merged.
#
# Requires the GitHub CLI (`gh`) authenticated as a repository admin, and the
# branch must already have branch protection with required status checks on.
#
# Usage: scripts/ci/require-contracts-check.sh [owner/repo] [branch]

set -euo pipefail

REPO="${1:-$(gh repo view --json nameWithOwner -q .nameWithOwner)}"
BRANCH="${2:-main}"
CHECK="Contracts CI (required)"

echo "Requiring \"$CHECK\" on $REPO@$BRANCH"

gh api \
  --method POST \
  -H "Accept: application/vnd.github+json" \
  "repos/$REPO/branches/$BRANCH/protection/required_status_checks/contexts" \
  -f "contexts[]=$CHECK" >/dev/null

echo "Required status checks on $BRANCH:"
gh api "repos/$REPO/branches/$BRANCH/protection/required_status_checks" \
  -q '.contexts[]'
