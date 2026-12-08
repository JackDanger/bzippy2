/* FFI shim for vendored libarchive (`external/libarchive`, built static by
 * build.rs under the ffi-anchor feature). Measurement oracle for the
 * confidence audit only; never part of the shipped crate.
 *
 * Read path: the library's own bzip2 filter + raw-format reader, driven
 * through archive_read_open_memory and archive_read_data — the same calls
 * bsdtar/bsdcat make. Write path: archive_write with the bzip2 filter and
 * raw-ish output into a memory sink (the filter itself wraps libbz2's
 * BZ2_bzCompress).
 */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "archive.h"
#include "archive_entry.h"

long la_bzip2_read(const unsigned char *src, size_t src_len,
                   unsigned char *dst, size_t dst_cap)
{
    struct archive *a = archive_read_new();
    archive_read_support_filter_bzip2(a);
    archive_read_support_format_raw(a);
    if (archive_read_open_memory(a, (void *)src, src_len) != ARCHIVE_OK) {
        const char *err = archive_error_string(a);
        fprintf(stderr, "la open: %s\n", err ? err : "?");
        archive_read_free(a);
        return -1;
    }
    struct archive_entry *ae;
    int st = archive_read_next_header(a, &ae);
    if (st != ARCHIVE_OK) {
        const char *err = archive_error_string(a);
        fprintf(stderr, "la next_header(0x%x): %s\n", st, err ? err : "?");
        archive_read_free(a);
        return -2;
    }
    size_t pos = 0;
    unsigned char probe;
    while (1) {
        size_t room = dst_cap - pos;
        ssize_t r;
        if (room > 0)
            r = archive_read_data(a, dst + pos, room);
        else {
            /* exact-fit: probe for more without writing to dst */
            r = archive_read_data(a, &probe, 1);
            if (r > 0) {
                archive_read_free(a);
                return -3; /* output larger than expected */
            }
        }
        if (r < 0) {
            const char *err = archive_error_string(a);
            fprintf(stderr, "la read: %s\n", err ? err : "?");
            archive_read_free(a);
            return -4;
        }
        if (r == 0)
            break;
        pos += (size_t)r;
    }
    archive_read_free(a);
    return (long)pos;
}

struct sink {
    unsigned char *buf;
    size_t cap, pos;
    int full;
};

static la_ssize_t sink_cb(struct archive *ar, void *data, const void *buffer, size_t length)
{
    (void)ar;
    struct sink *s = (struct sink *)data;
    if (s->pos + length > s->cap) {
        s->full = 1;
        return (la_ssize_t)-1; /* archive_write_data reports failure */
    }
    memcpy(s->buf + s->pos, buffer, length);
    s->pos += length;
    return (la_ssize_t)length;
}

/* Encode with libarchive's write filter (wraps BZ2_bzCompress, level 1..9 via
 * the compression-level option). Returns the written length or negative. */
long la_bzip2_write(const unsigned char *src, size_t src_len, int level,
                    unsigned char *dst, size_t dst_cap)
{
    struct sink s = { dst, dst_cap, 0, 0 };
    struct archive *a = archive_write_new();
    struct archive_entry *entry = archive_entry_new();
    char b[2] = { (char)(level + 48), 0 };
    archive_write_add_filter_bzip2(a);
    archive_write_set_filter_option(a, "bzip2", "compression-level", b);
    archive_write_set_format_raw(a);
    /* 0 = unblocked client writes: no zero padding past the end of the
     * bzip2 stream (the 10240-block default pads the final block). */
    archive_write_set_bytes_per_block(a, 0);
    if (archive_write_open(a, &s, NULL, sink_cb, NULL) != ARCHIVE_OK) {
        const char *err = archive_error_string(a);
        fprintf(stderr, "la open_w: %s\n", err ? err : "?");
        archive_write_free(a); archive_entry_free(entry);
        return -1;
    }
    archive_entry_set_pathname(entry, "bench");
    archive_entry_set_size(entry, (int64_t)src_len);
    archive_entry_set_filetype(entry, AE_IFREG);
    archive_entry_set_perm(entry, 0644);
    if (archive_write_header(a, entry) != ARCHIVE_OK) {
        const char *err = archive_error_string(a);
        fprintf(stderr, "la header: %s\n", err ? err : "?");
        archive_write_free(a); archive_entry_free(entry);
        return -2;
    }
    if (src_len) {
        if (archive_write_data(a, src, src_len) != (la_ssize_t)src_len) {
            const char *err = archive_error_string(a);
            fprintf(stderr, "la write: %s (%zu)\n", err ? err : "?", src_len);
            archive_write_free(a); archive_entry_free(entry);
            return -3;
        }
    }
    archive_write_close(a);
    archive_write_free(a);
    archive_entry_free(entry);
    if (s.full) return -4;
    return (long)s.pos;
}
