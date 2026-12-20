/*
 * raat_memfix.c — Minimal LD_PRELOAD shim fixing RAATServer's untracked Lua C
 * buffer memory growth on 256 MB ARMv7 DAC boards (R30 / X30 / R26II / X26III / DR70 / DR80).
 *
 * SPDX-License-Identifier: Apache-2.0
 *
 * Root cause (disassembled in Roon Bridge 2.x libraatmanager.so on linuxarmv7hf):
 *   During RAAT TCP audio streaming (roon_tcp.lua), every incoming audio packet
 *   is wrapped in a RAAT__ScriptBuffer userdata:
 *     1. lua_newuserdata(L, 16)           — Lua 5.3 GC sees only 16 bytes
 *     2. lua_alloc(L, NULL, 0, pkt_bytes) — directly invokes lua_getallocf()
 *                                           (realloc) WITHOUT updating g->GCdebt
 *   Because Lua's garbage collector undercounts packet memory by ~500x and uses
 *   a 200% default GC pause, ~80-165 MB of dead C packet buffers accumulate on
 *   the native heap before __gc finalizers run, exhausting a 231 MB RAM / 0-swap
 *   board after ~8-10 minutes of 24/96 FLAC playback and causing SquashFS code-page
 *   thrashing.
 *
 * Fix:
 *   Interposes libraatmanager.so's global PLT calls to luaL_newstate, lua_alloc,
 *   and lua_newuserdata (resolving real symbols from the caller's DSO via dladdr +
 *   RTLD_NOLOAD so it works even when .NET loads libraatmanager.so with RTLD_LOCAL).
 *   Tracks external C bytes allocated via lua_alloc() in a lock-free thread-local
 *   counter and feeds them into lua_gc(L, LUA_GCSTEP, kb) at the next official
 *   GC-safe entry point (lua_newuserdata), never touching the real-time ALSA thread.
 */
#define _GNU_SOURCE
#include <dlfcn.h>
#include <malloc.h>
#include <pthread.h>
#include <stddef.h>
#include <stdint.h>

/* Stable Lua 5.1 / 5.2 / 5.3 lua_gc opcodes */
#define RAAT_LUA_GCSTEP       5
#define RAAT_LUA_GCSETPAUSE   6
#define RAAT_LUA_GCSETSTEPMUL 7

/* Step Lua's incremental GC once 32 KiB of untracked C buffers accumulate */
#define STEP_THRESHOLD_BYTES  (32u * 1024u)
/* Trim glibc top-of-heap every 16 completed GC cycles */
#define TRIM_EVERY_CYCLES     16u

typedef void *(*fn_luaL_newstate_t)(void);
typedef void *(*fn_lua_alloc_t)(void *, void *, size_t, size_t);
typedef void *(*fn_lua_newuserdata_t)(void *, size_t);
typedef int   (*fn_lua_gc_t)(void *, int, int);

static fn_luaL_newstate_t   real_luaL_newstate   = NULL;
static fn_lua_alloc_t       real_lua_alloc       = NULL;
static fn_lua_newuserdata_t real_lua_newuserdata = NULL;
static fn_lua_gc_t          real_lua_gc          = NULL;

static pthread_mutex_t init_lock = PTHREAD_MUTEX_INITIALIZER;
static int syms_ready = 0;

static __thread size_t   tls_ext_bytes  = 0;
static __thread unsigned tls_gc_cycles  = 0;
static __thread int      tls_in_gc_step = 0;

void *luaL_newstate(void);
void *lua_alloc(void *L, void *ptr, size_t osize, size_t nsize);
void *lua_newuserdata(void *L, size_t size);

static void resolve_syms_from_caller(const void *caller_addr) {
    if (__atomic_load_n(&syms_ready, __ATOMIC_ACQUIRE))
        return;

    pthread_mutex_lock(&init_lock);
    if (!syms_ready) {
        void *dso = NULL;
        Dl_info dli;
        if (caller_addr && dladdr(caller_addr, &dli) && dli.dli_fname) {
            dso = dlopen(dli.dli_fname, RTLD_LAZY | RTLD_NOLOAD);
        }

        fn_luaL_newstate_t   fn_ns = dso ? (fn_luaL_newstate_t)dlsym(dso, "luaL_newstate")     : NULL;
        fn_lua_alloc_t       fn_al = dso ? (fn_lua_alloc_t)dlsym(dso, "lua_alloc")             : NULL;
        fn_lua_newuserdata_t fn_nu = dso ? (fn_lua_newuserdata_t)dlsym(dso, "lua_newuserdata") : NULL;
        fn_lua_gc_t          fn_gc = dso ? (fn_lua_gc_t)dlsym(dso, "lua_gc")                   : NULL;

        if (!fn_ns || fn_ns == &luaL_newstate)
            fn_ns = (fn_luaL_newstate_t)dlsym(RTLD_NEXT, "luaL_newstate");
        if (!fn_al || fn_al == &lua_alloc)
            fn_al = (fn_lua_alloc_t)dlsym(RTLD_NEXT, "lua_alloc");
        if (!fn_nu || fn_nu == &lua_newuserdata)
            fn_nu = (fn_lua_newuserdata_t)dlsym(RTLD_NEXT, "lua_newuserdata");
        if (!fn_gc)
            fn_gc = (fn_lua_gc_t)dlsym(RTLD_NEXT, "lua_gc");

        if (fn_ns && fn_ns != &luaL_newstate)   real_luaL_newstate   = fn_ns;
        if (fn_al && fn_al != &lua_alloc)       real_lua_alloc       = fn_al;
        if (fn_nu && fn_nu != &lua_newuserdata) real_lua_newuserdata = fn_nu;
        if (fn_gc)                              real_lua_gc          = fn_gc;

        if (real_luaL_newstate && real_lua_newuserdata) {
            __atomic_store_n(&syms_ready, 1, __ATOMIC_RELEASE);
        } else if (dso) {
            dlclose(dso);
        }
    }
    pthread_mutex_unlock(&init_lock);
}

void *luaL_newstate(void) {
    resolve_syms_from_caller(__builtin_return_address(0));
    if (!real_luaL_newstate)
        return NULL;

    void *L = real_luaL_newstate();
    if (L && real_lua_gc) {
        real_lua_gc(L, RAAT_LUA_GCSETPAUSE, 110);
        real_lua_gc(L, RAAT_LUA_GCSETSTEPMUL, 300);
    }
    return L;
}

void *lua_alloc(void *L, void *ptr, size_t osize, size_t nsize) {
    resolve_syms_from_caller(__builtin_return_address(0));
    if (!real_lua_alloc)
        return NULL;

    void *res = real_lua_alloc(L, ptr, osize, nsize);
    if (res && nsize > osize) {
        tls_ext_bytes += (nsize - osize);
    }
    return res;
}

void *lua_newuserdata(void *L, size_t size) {
    resolve_syms_from_caller(__builtin_return_address(0));
    if (!real_lua_newuserdata)
        return NULL;

    if (!tls_in_gc_step && real_lua_gc && tls_ext_bytes >= STEP_THRESHOLD_BYTES) {
        tls_in_gc_step = 1;
        size_t kb = tls_ext_bytes >> 10;
        tls_ext_bytes &= 1023u;
        if (kb > 65536u)
            kb = 65536u;
        int cycle_done = real_lua_gc(L, RAAT_LUA_GCSTEP, (int)kb);
        if (cycle_done) {
            if ((++tls_gc_cycles % TRIM_EVERY_CYCLES) == 0u) {
                malloc_trim(65536);
            }
        }
        tls_in_gc_step = 0;
    }

    return real_lua_newuserdata(L, size);
}
