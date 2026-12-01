/* libdxguid.a: the interface and class IDs of DirectDraw and Direct3D 7, 8 and 9, so programs need no INITGUID.
   Weak, a program that defines INITGUID itself still links. The headers of each Direct3D version define the same
   types, the dxguid-*.c files have the others. */

#define INITGUID
#define DECLSPEC_SELECTANY __attribute__((weak))
// clang-format off
#include <ddraw.h>
#include <d3d.h>
// clang-format on
