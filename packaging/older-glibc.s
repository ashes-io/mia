/* Linked into a release. Rust's standard library asks whether glibc has these functions, and does
   without them. The mere question makes systems before glibc 2.39 complain at each start, so it is
   answered here, for mia alone: there are none. */
.globl pidfd_spawnp, pidfd_getpid
.hidden pidfd_spawnp, pidfd_getpid
.set pidfd_spawnp, 0
.set pidfd_getpid, 0
.section .note.GNU-stack, "", @progbits
