# 0003: Linux in C, our programs in Rust, the parts that must never be wrong in Guizo

Status: proposed.

## Decision

1. The kernel is mainline Linux. We carry configuration, and patches only when a benchmark or a
   vulnerability demands one and it has been sent upstream.
2. What we write is Rust. Programs loaded into the kernel are eBPF under a GPL-compatible licence, which
   the kernel requires for schedulers.
   The tools that build, boot and measure the image are Python and shell: they run on the build machine
   and are not part of the system.
3. A part is written in [Guizo](https://github.com/cfigueiroa/guizo), with a machine-checked proof, when
   all three are true:
   - it is small and its correctness fits in one paragraph;
   - being wrong loses the system or opens it;
   - it needs nothing Guizo lacks.
4. Every Guizo part has a Rust twin, and both answer the same random inputs. If the Guizo toolchain
   breaks, the twin ships.

## Why not all of it in Guizo

By its own status page, Guizo programs reach a closed list of 301 system calls, without `io_uring`, raw
sockets or virtual network devices. The network is not modelled, there is no cryptography in the library,
constant time cannot be proved, and the compiler takes about 4 hours to build from source on a free
runner. Programs written for speed run 6% to 25% slower than Rust; simply written ones, 1.1 to 6.7
times slower. A kernel or an init system is out of reach today.

What it does well is exactly what an updater needs: it already has a proved record file that stayed
intact through 300 forced kills.

## Order of proved parts

1. The record of which slot to boot (T10).
2. The check of an update's manifest: sizes, order, version never going back. Signatures stay in a Rust
   library.
3. The decision of the sandbox policy: the same request and the same policy always give the same answer,
   and nothing unlisted is allowed.
