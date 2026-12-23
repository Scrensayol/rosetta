// luauDec (https://github.com/cl1ents/luauDec) as Rosetta runs a decompiler: a bytecode file in, the
// source on stdout. luauDec's own command line guesses whether a file is bytecode or source, and
// takes broken bytecode for source, so this calls the library.
#include <luauDec/Decompile.h>

#include <cstdio>
#include <fstream>
#include <iterator>
#include <string>

int main(int argc, char** argv)
{
    if (argc != 2)
    {
        fprintf(stderr, "usage: luaudec <bytecode>\n");
        return 2;
    }
    std::ifstream file(argv[1], std::ios::binary);
    const std::string bytecode((std::istreambuf_iterator<char>(file)), std::istreambuf_iterator<char>());
    try
    {
        const std::string source = Luau::Decompiler::decompile(bytecode);
        fwrite(source.data(), 1, source.size(), stdout);
        return 0;
    }
    // it says so itself: a refusal. Anything else it throws is a crash
    catch (const Luau::Decompiler::DecompileError& error)
    {
        fprintf(stderr, "%s\n", error.what());
        return 1;
    }
}
