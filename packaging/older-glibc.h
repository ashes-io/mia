/* Read before every C file of a release. For programs that ask for GNU's additions, the headers of
   glibc replace strtol and sscanf by those of C23, which systems before glibc 2.38 lack. */
#include <features.h>
#undef __GLIBC_USE_C23_STRTOL
#define __GLIBC_USE_C23_STRTOL 0
