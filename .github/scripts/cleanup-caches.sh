#!/usr/bin/env bash
# Deletes the GitHub Actions cache entries of this repository that no run used for DAYS days
# (default 2), the largest first, down to MIN_MIB MiB (default 1). magic-nix-cache keeps the Nix
# store there, path by path, and the repository has 10 GB: a dependency set superseded by a
# change of Cargo.lock (several hundred MiB per derivation) stayed until GitHub's own eviction
# after 7 days, and in between the current dependencies didn't fit, so every run built them
# again (docs/deployment.md). The many small paths are left to that eviction: deleting them one
# by one would use up the API's limit for little room.
# DRY_RUN=true only lists. Needs GH_TOKEN (actions: write) and REPO (owner/name); runs gh.
set -euo pipefail
dry_run="${DRY_RUN:-false}"
repo="${REPO:?}"
days="${DAYS:-2}"
min_bytes=$(( ${MIN_MIB:-1} * 1048576 ))
cutoff="$(date -u -d "$days days ago" +%Y-%m-%dT%H:%M:%SZ)"

# the entries first, then the deletions: deleting while paging would shift the pages. Entries
# of the same size come in no fixed order, so one may come on two pages: each id once.
stale=()
declare -A seen=()
page=1
while :; do
  rows="$(gh api "repos/$repo/actions/caches?sort=size_in_bytes&direction=desc&per_page=100&page=$page" \
    --jq '.actions_caches[] | "\(.id) \(.size_in_bytes) \(.last_accessed_at) \(.key)"')"
  [ -n "$rows" ] || break
  smaller=false
  while read -r id size accessed key; do
    if [ "$size" -lt "$min_bytes" ]; then
      smaller=true
      break
    fi
    # ISO times of one format compare as strings
    if [[ "$accessed" < "$cutoff" && -z "${seen[$id]:-}" ]]; then
      seen[$id]=1
      stale+=("$id $size $accessed $key")
    fi
  done <<<"$rows"
  [ "$smaller" = false ] || break
  page=$((page + 1))
done

freed=0
for entry in "${stale[@]}"; do
  read -r id size accessed key <<<"$entry"
  echo "$key: $((size / 1048576)) MiB, last used $accessed ($id)"
  freed=$((freed + size))
  [ "$dry_run" = true ] && continue
  # gone meanwhile (GitHub's own eviction) is as good as deleted
  if ! out="$(gh api -X DELETE "repos/$repo/actions/caches/$id" 2>&1)"; then
    case "$out" in
      *"HTTP 404"*) echo "  already gone" ;;
      *) echo "$out" >&2; exit 1 ;;
    esac
  fi
done
echo "${#stale[@]} entries, $((freed / 1048576)) MiB$([ "$dry_run" = true ] && echo " (dry run)")"
