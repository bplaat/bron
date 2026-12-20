# shellcheck shell=sh
# The download cache of the toolchains and ports, sourced by their build.sh. Pinned git checkouts are in
# .cache/git/<project>/ and files in .cache/downloads/<project>/, which `clean` and `cargo xtask clean`
# keep. BRON_OFFLINE=1 only uses the cache. The scripts set ROOT_DIR and CACHE_PROJECT and define msg and die.

# Fetches a commit of a repo once to the cache, when paths are given only those are checked out and
# submodules are fetched by setting SUBMODULES to their paths. Copies it to dir (unless present), where
# its patches are applied, usage: cached_clone <url> <commit> <dir> [path]...
cached_clone() {
    local url="$1" commit="$2" dir="$3" cache
    shift 3
    [ -d "$dir/.git" ] && return
    cache="$(basename "$url" .git)/$commit"
    # Another selection of the same commit is another checkout
    if [ -n "$*${SUBMODULES:-}" ]; then
        cache="$cache-$(echo "$* ${SUBMODULES:-}" | cksum | cut -d' ' -f1)"
    fi
    cache="$ROOT_DIR/.cache/git/$CACHE_PROJECT/$cache"
    if [ ! -d "$cache" ]; then
        [ "${BRON_OFFLINE:-}" != 1 ] || die "$url $commit isn't cached and BRON_OFFLINE=1 is set"
        msg "Fetching $url $commit"
        rm -rf "$cache.part"
        git init -q "$cache.part"
        git -C "$cache.part" remote add origin "$url"
        if [ $# -gt 0 ]; then
            git -C "$cache.part" fetch -q --depth 1 --filter=blob:none origin "$commit"
            git -C "$cache.part" sparse-checkout set --no-cone "$@"
        else
            git -C "$cache.part" fetch -q --depth 1 origin "$commit"
        fi
        git -C "$cache.part" -c advice.detachedHead=false checkout -q FETCH_HEAD
        if [ -n "${SUBMODULES:-}" ]; then
            # Without auto maintenance, which would keep writing to $cache.part in the background
            # shellcheck disable=SC2086
            git -C "$cache.part" -c gc.auto=0 -c maintenance.auto=false submodule update -q --init --depth 1 --jobs 8 $SUBMODULES
        fi
        mv "$cache.part" "$cache"
    fi
    rm -rf "$dir" "$dir.part"
    mkdir -p "$(dirname "$dir")"
    cp -a "$cache" "$dir.part"
    mv "$dir.part" "$dir"
}

# Downloads a file once to the cache, verifies it and sets downloaded to its path,
# usage: cached_download <name> <url> <sha256>
cached_download() {
    local url="$2" sha256="$3"
    downloaded="$ROOT_DIR/.cache/downloads/$CACHE_PROJECT/$1/$sha256/$(basename "$url")"
    if [ ! -f "$downloaded" ]; then
        [ "${BRON_OFFLINE:-}" != 1 ] || die "$url isn't cached and BRON_OFFLINE=1 is set"
        msg "Downloading $url"
        mkdir -p "$(dirname "$downloaded")"
        curl -fL --retry 3 -o "$downloaded.part" "$url"
        mv "$downloaded.part" "$downloaded"
    fi
    echo "$sha256  $downloaded" | shasum -a 256 -c - > /dev/null 2>&1 ||
        { rm -f "$downloaded"; die "Checksum mismatch for $url"; }
}
