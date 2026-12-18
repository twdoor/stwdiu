#!/usr/bin/env bash
# Exercise the tag build decision without contacting GitHub.
set -euo pipefail
cd "$(dirname "$0")/.."
sandbox=$(mktemp -d)
trap 'rm -rf "$sandbox"' EXIT

export PATH="$sandbox:$PATH" GITHUB_OUTPUT="$sandbox/output" GITHUB_SERVER_URL=https://github.com
export GITHUB_REPOSITORY=example/stwdiu GITHUB_SHA=abc123
export RELEASE_ASSETS="Stwdiu-x86_64.AppImage Stwdiu-Android-arm64-v8a.apk"
run='{"workflow_runs":[{
    "id":42, "head_repository":{"full_name":"example/stwdiu"},
    "head_branch":"main", "head_sha":"abc123", "path":".github/workflows/release.yml",
    "event":"workflow_dispatch", "status":"completed", "conclusion":"success"
}]}'
packages=$(jq -n --arg names "$RELEASE_ASSETS" '{
    total_count: 2, artifacts: ($names | split(" ") | map({
        name: ., expired: false, size_in_bytes: 123, digest: ("sha256:" + ("a" * 64))
    }))
}')

cat > "$sandbox/gh" <<'STUB'
#!/bin/sh
case "$2" in
    */workflows/release.yml/runs\?*) cat "$FIXTURES/runs" ;;
    */runs/42/artifacts) cat "$FIXTURES/artifacts" ;;
    *) exit 1 ;;
esac
STUB
chmod +x "$sandbox/gh"

check_lookup() {
    jq "$1" <<< "$run" > "$sandbox/runs"
    jq "$2" <<< "$packages" > "$sandbox/artifacts"
    : > "$GITHUB_OUTPUT"
    FIXTURES="$sandbox" bash scripts/find-release-build.sh > /dev/null
    if [[ $(cat "$GITHUB_OUTPUT") != "${3:-}" ]]; then
        echo "Unexpected release build decision for $1 / $2" >&2
        exit 1
    fi
}

check_lookup . . 'source_run=42'
check_lookup '.workflow_runs = []' .
check_lookup '.workflow_runs[0].head_sha = "different"' .
check_lookup '.workflow_runs[0].head_repository.full_name = "fork/stwdiu"' .
check_lookup '.workflow_runs[0].head_branch = "feature"' .
check_lookup '.workflow_runs[0].conclusion = "failure"' .
check_lookup . 'del(.artifacts[1])'
check_lookup . '.artifacts[0].expired = true'
check_lookup . '.artifacts[0].digest = null'
check_lookup . '.artifacts[1].name = "Stwdiu-Android-arm64-v8a-debug.apk"'
