# Gentoo, to put the system's tree together from the official binary packages. The list of recipes is the one of
# the day of image/snapshot; the tools are of the weekly stage before it. Both are pinned by digest.
FROM gentoo/portage:20261224@sha256:74a988afad52fdce59bcc210be6fdf2824e178dc3a55e03510a6005013732d41 AS recipes
FROM gentoo/stage3:systemd-20261221@sha256:f1409b2cd01d571ccba2067b3fc5de609eda991fa3d9185dab3bb36f0ffdcef5
COPY --from=recipes /var/db/repos/gentoo /var/db/repos/gentoo
# The keys that sign binary packages, as the stage brings them.
RUN getuto
