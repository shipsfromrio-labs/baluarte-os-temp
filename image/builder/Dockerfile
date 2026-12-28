# The tools that build the image, from the same dated snapshot as the image itself. Only one server keeps old
# snapshots, and it stops answering at times. bubblewrap is here to be measured beside our own sandbox, and
# apt to build the same system from Debian's packages.
FROM archlinux@sha256:ff915a70e9b20e35d4bd0b596df4d5955ad252c3df03b9fcc8f71890ea5ae334
ARG SNAPSHOT
RUN echo "Server = https://archive.archlinux.org/repos/$SNAPSHOT/\$repo/os/\$arch" > /etc/pacman.d/mirrorlist \
 && install() { pacman -Syyuu --noconfirm --needed --disable-download-timeout "$@"; } \
 && set -- \
      apt arch-install-scripts base-devel bc btrfs-progs bubblewrap clang cpio cryptsetup debian-archive-keyring \
      dosfstools e2fsprogs erofs-utils git lld llvm mtools musl openssl \
      python python-cryptography python-pefile rust rust-musl sbsigntools squashfs-tools systemd systemd-ukify zstd \
 && { install "$@" || { sleep 20; install "$@"; } || { sleep 60; install "$@"; }; } \
 && pacman -Scc --noconfirm
RUN git clone --quiet --depth 1 --branch v27.1 https://github.com/systemd/mkosi /opt/mkosi \
 && ln -s /opt/mkosi/bin/mkosi /usr/local/bin/mkosi
