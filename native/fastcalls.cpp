// The fast paths of the builtins the tracer records (luau.rs's TRACER), wrapped so that a call
// taking one is recorded just as one reaching the tracer's Lua wrapper is.
//
// Programs run with Luau's fast paths on, so table.insert(t, v) can run as a FASTCALL that never
// calls the function in table.insert, the tracer's wrapper included. luauF_table is the array of
// fast path functions the VM calls through; its entries for the traced builtins are swapped for
// the wrappers below, once per process. A wrapper calls the original and, when it took the call
// (it returned a result count, not -1 for "use the fallback"), records it. The fallback is a
// normal call, which reaches the Lua wrapper and is recorded there, so no call is recorded twice.
//
// A fast path runs in the middle of an instruction, so a wrapper must not touch the Lua stack or
// call back into Lua: it reads the arguments as plain values and hands them to Rust, which
// writes them the way the Lua wrapper's record does. It reads Luau's internal value layout, so
// it has to be compiled exactly as mlua compiles Luau (build.rs); luau.rs checks the result once
// at startup by running a few fast calls and comparing what was recorded.
//
// The array is const, so the swap has to make its page writable (see unlock). Its entries are only
// read through an index that's known at run time, so nothing could have folded them away.

#include "lua.h"
#include "lobject.h"
#include "lstate.h"
#include "lbuiltins.h"
#include "Luau/Bytecode.h"

#include <cstddef>
#include <cstdint>
#include <cstring>
#include <mutex>
#include <vector>

#ifdef _WIN32
#define WIN32_LEAN_AND_MEAN
#define NOMINMAX
#include <windows.h>
#else
#include <sys/mman.h>
#include <unistd.h>
#endif

// One argument as plain data: its type tag, and its value when it's one the trace writes out
struct RosettaArg
{
    int tag;
    int boolean;
    double number;
    float vector[3];
    const char* bytes;
    size_t length;
};

// Rust's side (luau.rs): whether this thread's run records calls, and the recording itself
extern "C" bool rosetta_tracing();
extern "C" void rosetta_trace(const char* label, const RosettaArg* args, int count);

namespace
{

luau_FastFunction originals[256];
const char* labels[256];

RosettaArg describe(const TValue* v)
{
    RosettaArg a = {};
    a.tag = ttype(v);
    switch (a.tag)
    {
    case LUA_TBOOLEAN:
        a.boolean = bvalue(v);
        break;
    case LUA_TNUMBER:
        a.number = nvalue(v);
        break;
    case LUA_TVECTOR:
        a.vector[0] = vvalue(v)[0];
        a.vector[1] = vvalue(v)[1];
        a.vector[2] = vvalue(v)[2];
        break;
    case LUA_TSTRING:
        a.bytes = getstr(tsvalue(v));
        a.length = tsvalue(v)->len;
        break;
    default:
        break;
    }
    return a;
}

// Whether the FASTCALL is in the Roblox environment's own code (luau.rs loads roblox.luau as
// "=roblox"). It keeps the library functions it uses in locals from before the tracer wraps them,
// so its calls were never recorded; Luau compiles a call through such a local to a FASTCALL too,
// which must stay unrecorded. A fast path runs in its caller's frame, so L->ci is the caller
bool in_environment(lua_State* L)
{
    const TValue* func = L->ci->func;
    if (!ttisfunction(func) || clvalue(func)->isC)
        return false;
    const TString* source = clvalue(func)->l.p->source;
    return source && strcmp(getstr(source), "=roblox") == 0;
}

// The arguments a fast path gets: the first in arg0, the rest from args on, nparams in all
template<int Id>
int traced(lua_State* L, StkId res, TValue* arg0, int nresults, StkId args, int nparams)
{
    if (!rosetta_tracing() || in_environment(L))
        return originals[Id](L, res, arg0, nresults, args, nparams);

    // described before the call: its results may land where an argument was
    std::vector<RosettaArg> described;
    if (nparams >= 1)
        described.push_back(describe(arg0));
    for (int i = 1; i < nparams; ++i)
        described.push_back(describe(&args[i - 1]));

    int n = originals[Id](L, res, arg0, nresults, args, nparams);
    if (n >= 0)
        rosetta_trace(labels[Id], described.data(), int(described.size()));
    return n;
}

// Makes the array writable, and gives back a way to undo that. Windows hands back the old
// protection, which is restored exactly. Unix has no cheap way to read it, and the page may hold
// other data that has to stay writable, so it stays writable
#ifdef _WIN32
struct Unlocked
{
    void* at;
    size_t size;
    DWORD old;
};

bool unlock(void* at, size_t size, Unlocked& out)
{
    out = {at, size, 0};
    return VirtualProtect(at, size, PAGE_READWRITE, &out.old) != 0;
}

bool relock(const Unlocked& u)
{
    DWORD ignored;
    return VirtualProtect(u.at, u.size, u.old, &ignored) != 0;
}
#else
struct Unlocked
{
};

bool unlock(void* at, size_t size, Unlocked&)
{
    uintptr_t page = uintptr_t(sysconf(_SC_PAGESIZE));
    uintptr_t start = uintptr_t(at) & ~(page - 1);
    uintptr_t end = (uintptr_t(at) + size + page - 1) & ~(page - 1);
    return mprotect(reinterpret_cast<void*>(start), end - start, PROT_READ | PROT_WRITE) == 0;
}

bool relock(const Unlocked&)
{
    return true;
}
#endif

template<int Id>
void wrap(luau_FastFunction* table, const char* label)
{
    originals[Id] = table[Id];
    labels[Id] = label;
    table[Id] = traced<Id>;
}

} // namespace

// Swaps the traced builtins' fast paths for the wrappers, once per process. 0 when it's done,
// -1 when the array's page can't be made writable
extern "C" int rosetta_wrap_fastcalls()
{
    static std::once_flag once;
    static int result = 0;
    std::call_once(once, [] {
        luau_FastFunction* table = const_cast<luau_FastFunction*>(luauF_table);
        Unlocked unlocked;
        if (!unlock(table, sizeof(luauF_table), unlocked))
        {
            result = -1;
            return;
        }
        // the names the tracer records them under. buffer.writei8 and buffer.writeu8 share one
        // fast path (and so do the 16 and 32 bit pairs), which can't tell which was called, so
        // the tracer records both under the unsigned name too
        wrap<LBF_TABLE_INSERT>(table, "table.insert");
        wrap<LBF_TABLE_CLEAR>(table, "table.clear");
        wrap<LBF_SETMETATABLE>(table, "setmetatable");
        wrap<LBF_RAWSET>(table, "rawset");
        wrap<LBF_BUFFER_WRITEU8>(table, "buffer.writeu8");
        wrap<LBF_BUFFER_WRITEU16>(table, "buffer.writeu16");
        wrap<LBF_BUFFER_WRITEU32>(table, "buffer.writeu32");
        wrap<LBF_BUFFER_WRITEF32>(table, "buffer.writef32");
        wrap<LBF_BUFFER_WRITEF64>(table, "buffer.writef64");
        if (!relock(unlocked))
            result = -1;
    });
    return result;
}
