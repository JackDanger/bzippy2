/* FFI anchor shim: the canonical libbzip2 (vendor/bzip2, built unmodified)
 * as a measurement oracle for bzippy2's native encoder.
 *
 * Per-section timing without patching the C: every vendored .c file is
 * compiled with -Dfprintf=anchor_fprintf, and the timed entry runs the
 * compressor at verbosity 3. libbzip2's VPrintf lines sit on its own stage
 * boundaries; anchor_fprintf turns each one into a timestamp and prints
 * nothing. Untimed entries run at verbosity 0 (no hook calls at all).
 */
#include <stdio.h>
#include <stdarg.h>
#include <string.h>
#include <time.h>
#include "bzlib.h"

/* Section accumulators (ns), see enum in src/ffi_anchor.rs:
 * 0 bwt, 1 mtf+rle2, 2 huffman tables, 3 selector+code-length emit,
 * 4 symbol emit, 5 total. rle1+crc+io = total - sum(0..4). */
static unsigned long long acc[6];
static unsigned long long t_blk, t_sorted, t_mtf, t_map, t_lens;
static int fallback_blocks;

static unsigned long long now_ns(void) {
    struct timespec ts;
    clock_gettime(CLOCK_MONOTONIC, &ts);
    return (unsigned long long)ts.tv_sec * 1000000000ull + ts.tv_nsec;
}

static int starts(const char *s, const char *p) { return strncmp(s, p, strlen(p)) == 0; }

int anchor_fprintf(FILE *f, const char *fmt, ...) {
    (void)f;
    unsigned long long t = now_ns();
    if (starts(fmt, "    block %d: crc")) {
        t_blk = t;
    } else if (starts(fmt, "      %d work,")) {
        t_sorted = t;
    } else if (starts(fmt, "    too repetitive")) {
        fallback_blocks++;
        t_sorted = 0; /* fallback sort follows; sort end is unknown */
    } else if (starts(fmt, "      %d in block")) {
        if (t_sorted == 0) t_sorted = t; /* fallback / <10000: sort+mtf in bwt */
        acc[0] += t_sorted - t_blk;
        acc[1] += t - t_sorted;
        t_mtf = t;
    } else if (starts(fmt, "      bytes: mapping")) {
        acc[2] += t - t_mtf;
        t_map = t;
    } else if (starts(fmt, "code lengths %d")) {
        acc[3] += t - t_map;
        t_lens = t;
    } else if (starts(fmt, "codes %d")) {
        acc[4] += t - t_lens;
        t_sorted = 0;
    }
    return 0;
}

int anchor_compress(char *dst, unsigned int *dst_len, const char *src, unsigned int src_len,
                    int level, unsigned long long *phases /* [6] or NULL */) {
    if (!phases)
        return BZ2_bzBuffToBuffCompress(dst, dst_len, (char *)src, src_len, level, 0, 0);
    memset(acc, 0, sizeof acc);
    t_sorted = 0;
    fallback_blocks = 0;
    unsigned long long t0 = now_ns();
    int r = BZ2_bzBuffToBuffCompress(dst, dst_len, (char *)src, src_len, level, 3, 0);
    acc[5] = now_ns() - t0;
    memcpy(phases, acc, sizeof acc);
    return r;
}

int anchor_fallback_blocks(void) { return fallback_blocks; }

int anchor_decompress(char *dst, unsigned int *dst_len, const char *src, unsigned int src_len) {
    return BZ2_bzBuffToBuffDecompress(dst, dst_len, (char *)src, src_len, 0, 0);
}
