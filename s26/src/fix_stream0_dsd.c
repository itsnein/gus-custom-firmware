/*
 * fix_stream0_dsd.c — Minimal LD_PRELOAD shim fixing Native DSD Direct playback
 * in CelMusper 6.0.0 on Linux USB-Audio devices.
 *
 * SPDX-License-Identifier: Apache-2.0
 *
 * Background:
 *   Linux's snd-usb-audio driver (sound/usb/proc.c) prints native DSD altsets in
 *   /proc/asound/cardN/stream0 as:
 *       Format: SPECIAL DSD_U32_BE
 *   CelMusper 6.0.0's Rust stream0 parser strips "Format: " but not "SPECIAL ",
 *   causing native DSD Direct matching and the x32 DSD bit-rate multiplier to fail.
 *
 *   This shim intercepts read-only opens of /proc/asound/card<N>/stream0 and strips
 *   "SPECIAL " after "Format: " in an in-memory memfd copy. It never touches audio
 *   buffers, ALSA calls, or any other file.
 */
#define _GNU_SOURCE
#include <dlfcn.h>
#include <errno.h>
#include <fcntl.h>
#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <sys/syscall.h>
#include <unistd.h>

static int (*real_open)(const char *, int, ...) = NULL;
static int (*real_open64)(const char *, int, ...) = NULL;
static int (*real_openat)(int, const char *, int, ...) = NULL;
static int (*real_openat64)(int, const char *, int, ...) = NULL;
static FILE *(*real_fopen)(const char *, const char *) = NULL;
static FILE *(*real_fopen64)(const char *, const char *) = NULL;

static void init_syms(void) {
    if (!real_open)     real_open     = dlsym(RTLD_NEXT, "open");
    if (!real_open64)   real_open64   = dlsym(RTLD_NEXT, "open64");
    if (!real_openat)   real_openat   = dlsym(RTLD_NEXT, "openat");
    if (!real_openat64) real_openat64 = dlsym(RTLD_NEXT, "openat64");
    if (!real_fopen)    real_fopen    = dlsym(RTLD_NEXT, "fopen");
    if (!real_fopen64)  real_fopen64  = dlsym(RTLD_NEXT, "fopen64");
}

static int is_stream0_path(const char *path) {
    if (!path || strncmp(path, "/proc/asound/card", 17) != 0)
        return 0;
    const char *p = path + 17;
    if (*p < '0' || *p > '9')
        return 0;
    while (*p >= '0' && *p <= '9')
        p++;
    return strcmp(p, "/stream0") == 0;
}

static int open_filtered_stream0(const char *path, int flags) {
    init_syms();
    int (*open_fn)(const char *, int, ...) = real_open64 ? real_open64 : real_open;
    if (!open_fn)
        return -1;

    int rfd = open_fn(path, O_RDONLY | O_CLOEXEC);
    if (rfd < 0)
        return -1;

    size_t cap = 65536;
    char *in_buf = malloc(cap);
    char *out_buf = malloc(cap);
    if (!in_buf || !out_buf) {
        free(in_buf);
        free(out_buf);
        return rfd;
    }

    size_t len = 0;
    while (len + 1 < cap) {
        ssize_t n = read(rfd, in_buf + len, cap - 1 - len);
        if (n < 0) {
            if (errno == EINTR) continue;
            break;
        }
        if (n == 0) break;
        len += (size_t)n;
    }
    in_buf[len] = '\0';

    const char *needle = "Format: SPECIAL ";
    const size_t needle_len = 16;
    size_t i = 0, o = 0;
    int modified = 0;
    while (i < len) {
        if (i + needle_len <= len && memcmp(in_buf + i, needle, needle_len) == 0) {
            memcpy(out_buf + o, "Format: ", 8);
            o += 8;
            i += needle_len;
            modified = 1;
        } else {
            out_buf[o++] = in_buf[i++];
        }
    }

    if (!modified) {
        free(in_buf);
        free(out_buf);
        lseek(rfd, 0, SEEK_SET);
        return rfd;
    }

    unsigned int mfd_flags = (flags & O_CLOEXEC) ? MFD_CLOEXEC : 0;
    int mfd = (int)syscall(SYS_memfd_create, "stream0_dsd", mfd_flags);
    if (mfd < 0) {
        free(in_buf);
        free(out_buf);
        lseek(rfd, 0, SEEK_SET);
        return rfd;
    }

    close(rfd);
    size_t written = 0;
    while (written < o) {
        ssize_t w = write(mfd, out_buf + written, o - written);
        if (w <= 0) {
            if (w < 0 && errno == EINTR) continue;
            break;
        }
        written += (size_t)w;
    }
    lseek(mfd, 0, SEEK_SET);
    free(in_buf);
    free(out_buf);
    return mfd;
}

int open(const char *path, int flags, ...) {
    init_syms();
    if ((flags & O_ACCMODE) == O_RDONLY && is_stream0_path(path))
        return open_filtered_stream0(path, flags);
    mode_t mode = 0;
    if (flags & (O_CREAT | O_TMPFILE)) {
        va_list ap;
        va_start(ap, flags);
        mode = (mode_t)va_arg(ap, int);
        va_end(ap);
        return real_open(path, flags, mode);
    }
    return real_open(path, flags);
}

int open64(const char *path, int flags, ...) {
    init_syms();
    if ((flags & O_ACCMODE) == O_RDONLY && is_stream0_path(path))
        return open_filtered_stream0(path, flags);
    mode_t mode = 0;
    if (flags & (O_CREAT | O_TMPFILE)) {
        va_list ap;
        va_start(ap, flags);
        mode = (mode_t)va_arg(ap, int);
        va_end(ap);
        return real_open64(path, flags, mode);
    }
    return real_open64(path, flags);
}

int openat(int dirfd, const char *path, int flags, ...) {
    init_syms();
    if ((flags & O_ACCMODE) == O_RDONLY && is_stream0_path(path))
        return open_filtered_stream0(path, flags);
    mode_t mode = 0;
    if (flags & (O_CREAT | O_TMPFILE)) {
        va_list ap;
        va_start(ap, flags);
        mode = (mode_t)va_arg(ap, int);
        va_end(ap);
        return real_openat(dirfd, path, flags, mode);
    }
    return real_openat(dirfd, path, flags);
}

int openat64(int dirfd, const char *path, int flags, ...) {
    init_syms();
    if ((flags & O_ACCMODE) == O_RDONLY && is_stream0_path(path))
        return open_filtered_stream0(path, flags);
    mode_t mode = 0;
    if (flags & (O_CREAT | O_TMPFILE)) {
        va_list ap;
        va_start(ap, flags);
        mode = (mode_t)va_arg(ap, int);
        va_end(ap);
        return real_openat64(dirfd, path, flags, mode);
    }
    return real_openat64(dirfd, path, flags);
}

FILE *fopen(const char *path, const char *mode) {
    init_syms();
    if (mode && mode[0] == 'r' && !strchr(mode, '+') && is_stream0_path(path)) {
        int fd = open_filtered_stream0(path, O_RDONLY | O_CLOEXEC);
        if (fd >= 0) {
            FILE *fp = fdopen(fd, "r");
            if (fp) return fp;
            close(fd);
        }
    }
    return real_fopen(path, mode);
}

FILE *fopen64(const char *path, const char *mode) {
    init_syms();
    if (mode && mode[0] == 'r' && !strchr(mode, '+') && is_stream0_path(path)) {
        int fd = open_filtered_stream0(path, O_RDONLY | O_CLOEXEC);
        if (fd >= 0) {
            FILE *fp = fdopen(fd, "r");
            if (fp) return fp;
            close(fd);
        }
    }
    return real_fopen64(path, mode);
}
