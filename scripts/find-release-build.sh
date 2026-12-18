#!/usr/bin/env bash
# Only a successful manual run of this workflow on main may replace a tag build.
set -euo pipefail

api="repos/$GITHUB_REPOSITORY/actions"
query="event=workflow_dispatch&branch=main&status=success&head_sha=$GITHUB_SHA&per_page=1"
if ! runs=$(gh api "$api/workflows/release.yml/runs?$query"); then
    echo "::warning::Could not check previous builds. Building from source."
    exit 0
fi

run_id=$(jq -r --arg repo "$GITHUB_REPOSITORY" --arg sha "$GITHUB_SHA" '
    .workflow_runs[0] | select(
        .head_repository.full_name == $repo and .head_branch == "main" and .head_sha == $sha
        and .path == ".github/workflows/release.yml" and .event == "workflow_dispatch"
        and .status == "completed" and .conclusion == "success"
    ) | .id
' <<< "$runs")
if [[ -z "$run_id" ]]; then
    echo "No verified main build for $GITHUB_SHA. Building from source."
    exit 0
fi

# The signed APK and debug APK have distinct names. Never mix runs or accept a
# partial set, even if a previous release used the same version number.
if ! artifacts=$(gh api "$api/runs/$run_id/artifacts") ||
    ! jq -e --arg assets "$RELEASE_ASSETS" '
        ($assets | split(" ") | sort) as $expected |
        .total_count == ($expected | length) and
        (.artifacts | map(.name) | sort) == $expected and
        all(.artifacts[]; .expired == false and .size_in_bytes > 0 and
            (.digest // "" | test("^sha256:[0-9a-f]{64}$")))
    ' <<< "$artifacts" > /dev/null; then
    echo "Run $run_id lacks a complete release package set. Building from source."
    exit 0
fi

echo "Reusing $GITHUB_SERVER_URL/$GITHUB_REPOSITORY/actions/runs/$run_id"
echo "source_run=$run_id" >> "$GITHUB_OUTPUT"
