# Programs

The system itself is read-only and has no package manager. Programs come in a box: the system of another distribution,
with its own `apt`, `dnf`, `pacman` or `apk`, set apart from yours. Whatever happens in a box, the system around it
stays as it was signed.

```
run0 baluarte box create dev            # Debian; or --from fedora, ubuntu, alpine, arch
baluarte box enter dev                  # you are root in there: apt update && apt install ripgrep
baluarte box run dev -- rg --version    # one command, from outside
baluarte box export dev rg              # and from now on just: rg
```

Making, changing and removing a box is for root, with `run0`. Members of the group `wheel` use it as they are.
`baluarte box` alone lists all commands, and `baluarte box list` the boxes. What you install stays after a restart and
after an update of the system.

## What a box sees

Nothing of yours, until you say so:

```
run0 baluarte box share dev ~/code
baluarte box stop dev                   # shares and limits count from the next start of the box
```

In the box the folder has its full name, `/var/home/ana/code`. A command that you run while you are in it starts there.
What root of the box writes in it belongs to you. A folder of root, or outside `/home`, `/srv`, `/mnt` and `/media`,
cannot be shared. Whoever controls the box controls what is in the folder, so do not share all of your home.

- Root of a box is a user without rights outside, from a range of users that only this box has. It has no right to
  mount, to see other processes, to make devices or to load anything into the kernel, and cannot get one.
- A box has a network of its own, and reaches the world through your machine, over IPv4 and IPv6. It cannot ask a cloud
  for the keys of the machine.
- A box takes 3/4 of the memory at most. `run0 baluarte box limit dev --memory 2G --cpus 2` sets less. When it wants
  more, the kernel ends something in the box and nothing outside.
- A box that nobody uses ends by itself after a minute, and the next command starts it again.

## An image of Docker Hub

```
run0 baluarte box create web --from docker.io/nginx:1.29
run0 baluarte box publish web 8080:80   # port 8080 of the machine leads to port 80 of the box
run0 baluarte box service web           # runs what the image says, whenever the machine is on
```

Any registry works: `ghcr.io/...`, `quay.io/...`. The name of the registry has to be there, and `latest` is what you get
without a version. A name can move to another image, so `create` tells you the digest:
`--from docker.io/nginx@sha256:...` is the same one for ever. Every part has to have the SHA-256 that the list of the
image names.

For images that are not for everybody, `run0 baluarte box login ghcr.io` asks for your user and password, and keeps them
if the registry takes them. Better than your password is a token that can only read images. A script writes the two in
two lines: `printf '%s\n' "$user" "$token" | baluarte box login ghcr.io`. They are in a file that only root can read,
and no box sees it. `box logout ghcr.io` forgets them.

Many images want to be told something, most of all databases. This is a program and its database, each in a box:

```
run0 baluarte box create db --from docker.io/postgres:18
run0 baluarte box set db POSTGRES_PASSWORD      # asks for it, and nobody sees it on the screen or in a list
run0 baluarte box service db
run0 baluarte box create app --from ghcr.io/somebody/app:1
run0 baluarte box set app DB_HOST=db
run0 baluarte box reach app db:5432             # this port of that box, which it finds under its name, and no other
run0 baluarte box service app
run0 baluarte box publish app 8080:80 && run0 baluarte box stop app
```

No box reaches another one until you say so. Variables and ways stay through `renew`. Only root reads the value of a
variable, outside and in the box, but every program of the box finds it. A database takes the first password that it
sees and keeps it with its data: another one later goes the way of that database.

Most programs come with a file that says all this. The next part is about those.

An image makes a box like the others, and what you change in it stays. Its program runs as the user that the image
names. It cannot have more rights than any box, so an image that wants them, like one that runs Docker, does not work.

## A Dockerfile

```
run0 baluarte box create app --from .                     # the Dockerfile of this folder
run0 baluarte box create app --from ~/app --file Dockerfile.dev --target test --arg VERSION=3
run0 baluarte box renew app                               # follows it again, with what is in the folder now
run0 baluarte box renew app --fresh                       # and runs every step
```

Every stage of the file is a box for as long as it takes, and the last one becomes yours. So whatever a `RUN` gets from
the internet and starts is as closed as in any other box, and it never sees a folder of yours: `COPY` hands it files.
A link in your folder that leads out of it leads nowhere here. Only the stages that the last one needs are made.

It knows `FROM`, `RUN`, `COPY`, `ADD` of files, `ENV`, `ARG`, `WORKDIR`, `USER`, `ENTRYPOINT`, `CMD`, `SHELL`, `VOLUME`,
texts between `<<END` and `END`, and `.dockerignore`. What it cannot do is an error with the line, and leaves nothing.

- **A step that ran less than a day ago does not run again** if the image, the commands and the files before it are the
  same. Docker keeps what it got for as long as you let it, so a box could miss the fixes in the packages of its system
  for months. This needs btrfs, which an installed machine has. Elsewhere every step runs.
- **`RUN --mount`**: a `cache` and a `tmpfs` are folders of the box, so what they get stays in it. A `bind` is a copy. A
  `secret` or an `ssh` that the step must have is an error, and any other one is not there.
- **`ADD` of an address or of a tar file** is an error. `RUN curl` with `sha256sum --check` says what comes, and
  `RUN tar` what opens.
- The value of an `--arg` stays with the box for the next `renew`, and only root reads it. It is no place for a password
  all the same: the step that gets it can write it into the files.

## A compose.yaml

Many programs come with a `compose.yaml`, which describes them and what they need for Docker Compose. Put it in a
folder of its own, with a file `.env` if it wants one, and:

```
cd ~/blog
baluarte compose show                   # what `up` would do, as the commands of this page, and what will be different
run0 baluarte compose up                # makes the boxes and starts them, and again whenever the machine starts
run0 baluarte compose down              # deletes the boxes; the volumes stay, unless you add --volumes
```

In the end `up` looks at every box for a moment, and says which programs did not stay. `journalctl -u baluarte-box@NAME`
has what such a one said.

After a change in the file, `up` again changes the boxes that it is about and leaves the others alone. Each service is a
box with its name, so `baluarte box list`, `box enter`, `box renew` and `box auto` work as with any other. Services
that share a network in the file reach each other under their names, and no box from elsewhere reaches them.

- **Volumes** are folders in `/var/lib/baluarte/volume`, in the copies of `baluarte backup` as everything there.
  `run0 baluarte box volumes` lists them. A new one starts with what the image has at that place.
- **A folder next to the file** that is empty or not there yet, like `./data:/data`, becomes a volume too. Programs in
  a box write as many users, which a folder of yours cannot tell apart. One that has files stays your folder, and the
  box only reads it if it belongs to root.
- **A file or a folder with `:ro`** comes in as it is, and the box cannot change it.
- **`secrets` and `configs`** come from a `file:`, and the box only reads them.
- **`build:`** names a folder with a Dockerfile, as above. `up` makes it once, and `up --build` again.
- **A port of 127.0.0.1** stays closed. From the machine ask the address of the box, as with any service.

What a box cannot be is an error, and nothing is done: `privileged`, `devices`, the socket of Docker, the network of the
machine. What it does without, like `healthcheck`, `show` and `up` say in one line each. Nothing is left out in silence,
and a word that this does not know is an error too.

The same without a file, for a box of your own:

```
run0 baluarte box volume db files /data                 # and for another box too, if you want: --read-only
run0 baluarte box share web ~/blog/conf --as /etc/nginx/conf.d --read-only
run0 baluarte box reach web db                          # every port of it, and `box alias db store` is another name
run0 baluarte box service web --user 1000 --arguments -- --verbose
```

## A newer system for a box

```
run0 baluarte box renew web                               # the same name as before, as it is now
run0 baluarte box renew web --from docker.io/nginx:1.30   # or another one
run0 baluarte box keep web /etc/nginx                     # this folder outlives the system of the box
```

`renew` puts another system in the place of the one in the box. All that you changed in the old one is gone, except for
the folders that the box keeps, its ports, limits, shares and service. The folders that the image calls volumes, like
the one with the files of a database, are kept without asking. `baluarte box list` names them all.

The new system comes and opens while the old one works. Then the box stops for the copy of what it keeps, which on btrfs
takes no space, and the two change places in one step. If something fails before that step, the box is what it was. If
the image is the one that the box has, nothing happens at all. A newer database can change its files so that the older
one cannot read them any more: `baluarte backup now` before that, if they matter.

If the box has a service, `renew` watches it for 20 seconds. One that ends with an error in the new system sends the box
back to the old one, with its files as they were before. What it wrote in those seconds is gone, also
in its volumes, except for one that another box has too.

`run0 baluarte box auto web` does all this every day. A system that did not hold is not tried again, only the next one,
and `baluarte box list` says so. This is for images whose name moves on, like `nginx:1.29`. It does not know whether you
want the next great version of a database: name the version as far as you trust it. `box auto web --off` ends it.

For a box of Debian or another distribution `renew` starts again from the list of this system, without the packages that
you installed. Update such a box from inside instead.

## Back to an earlier moment, and a box to break

```
run0 baluarte box save dev before-upgrade
run0 baluarte box back dev before-upgrade     # all that is in it is as it was, as often as you want
run0 baluarte box copy dev try                # another box with the same in it, for somebody who may break it
```

`save` stops the box for the copy, and starts its service again. On btrfs, which is what an installed
machine has, the copy takes only the space of what changes later. The volumes that no other box has are in it. Folders
that you share are not: they are yours, and not of the box. Neither are ports, limits and shares, so `back` leaves them
as they are.

What a box is now is gone after `back`. If you may want it, `save` it first under another word. `baluarte box list` has
the moments, `save dev before-upgrade --off` forgets one, and `remove` all of them. They are on the same disk, so a
[copy on another one](backup.md) is still worth having.

A copy starts with no share, port, variable or service, so nothing secret goes along except for what is in its files.
With it several agents can each be root in a box of their own, and install what they want.

## A service in a box

`run0 baluarte box service web -- nginx -g 'daemon off;'` runs that whenever the machine is on. It has to stay in the
foreground, starts again five seconds after a failure, and writes to `journalctl -u baluarte-box@web`. The machine
reaches it at the address of the box, `10.213.N.2`, where N is in `/var/lib/baluarte/box/web/number`. Others reach the
ports that you `publish`, while the box is on. They need no line in the firewall. For a program that
refuses to run as root, put `setpriv --reuid=NAME --regid=NAME --init-groups` before it.

## An agent with the programs of a box

An agent that writes code needs compilers, which this system does not have, and a [cell](../adr/0004-agents.md), which
lets it touch only what it was given. This gives it both:

```
cd ~/code/project
run0 baluarte box agent dev -- cargo test
run0 baluarte box agent dev --connect 443 -- my-agent
```

The command runs as you and sees the files of the box, read-only, in place of those of the system. It may change the
folder where you are and nothing else: not the box, not `.git`, which git would obey later when you run it. It has no
network, except for the ports that `--connect` names. It gets half of the memory and none of the variables around it.
Afterwards the report of the cell says what it was refused. For a key that the agent needs, put a file in the folder.

An agent that takes a night should not need you, nor lose its work to a restart:

```
run0 baluarte box job dev fix-tests --connect 443 -- my-agent
run0 baluarte box jobs                  # works, done, tries again soon, or gave up
journalctl -u baluarte-job@dev:fix-tests
```

A job works in the same cell and folder. If the machine restarts, it starts again, so the command has to go on from what
is in the folder. If it fails, it starts again after 5 seconds, later after up to 10 minutes, and gives up after 5
failures or as many as `--tries` says. A restart of the machine is no failure. Its home is empty at every start: for an
agent that keeps its session there, use `-- sh -c 'HOME=$PWD/.home exec my-agent --continue'`. Nobody but root sees what
a job was told. `job dev fix-tests --off` ends and forgets it.

Distrobox and Toolbx give a program everything that you have, and a container gives it everything in the container.
Here one install of the tools serves many agents, and none of them can change the tools for the next.

## Where the systems come from

`/usr/lib/baluarte/box/sources` names the file, the servers and the SHA-256 for each distribution. That list is part of
the signed system. Nothing opens a file before its sum is right, so a server cannot give you another one. Any other tar
file of a system works too: `create NAME --from URL --sha256 SUM`.

## Why it is like this

- **Distrobox and Toolbx**, on Fedora Silverblue and others, are made to feel like the system: the home, the devices and
  the network of the person are all inside. Distrobox says itself that isolation is not what it is for. Our box starts
  from nothing and gets what you name.
- **Bottlerocket** and **Flatcar** also have a read-only system and bring tools in a container, `admin` and `toolbox`.
  Both are for looking after the machine, and have rights over it.
- **NixOS** runs its containers with `systemd-nspawn`, which is what we use as well. It is part of systemd, so it adds
  nothing to the image. podman 6.2.1 is a package of 90 MB, and needs conmon, netavark, passt and more.
- `importctl` of systemd could fetch the systems. It needs libarchive, and with it libxml2, ICU and the library of C++:
  50 MB, and a library that this system leaves out. We use what is there, `curl`, `sha256sum` and `zstd`, and add `tar`.
  For images there is a small program of ours, `pull`, which reads the lists and leaves the work to the same four. Each
  layer opens in a folder of its own and overlayfs of the kernel joins them, so that no layer writes through a link
  that the one before it left.
- A box starts with an empty `/run`, as a machine does, and `hatch` then puts into it what the image has there. With
  Docker those files are simply there, and MariaDB for one does not start without them.
- **Docker Compose** and **podman-compose** give a service the rights that its file asks for, and `privileged` is one
  word. Podman's Quadlet wants another file for each container. `baluarte compose` reads the file that a project already
  has and turns it into `baluarte box`, so whatever it makes is as closed as any box. It reads YAML with
  [saphyr-parser](https://github.com/saphyr-rs/saphyr), which has no `unsafe`, and keeps every value as it is written:
  a version `1.10` is not the number 1.1.
- **Docker** makes images with BuildKit, a service of root that every member of the group `docker` can tell what to do.
  **Buildah** and **Podman** do it without a service, and start each `RUN` in a new container of `runc` or `crun`. Here
  a small program, `bake`, reads the file and tells the boxes that are there anyway what to do. To copy files it runs in
  the box that has them and in the one that gets them, and only a stream goes between the two: root of the machine never
  opens a name that somebody else chose. With such names a Dockerfile could delete files of the machine in BuildKit
  (CVE-2024-23652) and show them to a `RUN` in Buildah (CVE-2024-9407).
- `machinectl shell` needs an init and D-Bus in the box. Images of distributions have neither. `nsenter` would bring a
  process of yours into the box. So the box has a small program of ours, `hatch`, as its first process. It makes the
  terminal or the pipes of a command inside, and hands out only the other ends. Nothing of yours goes in.

## What does not work yet

- In a `Dockerfile`: `ONBUILD`, `HEALTHCHECK`, `ADD` from elsewhere, `COPY --parents`, `RUN --network`, and rights
  that belong to a file, as `setcap` gives them, when `COPY --from` takes that file along.
- In a `compose.yaml`: `extends`, several files at once, and more than one box for a service. `depends_on` does not
  wait: a program whose database is not there yet ends, and starts again.
- Programs with windows, sound and the graphics card: a box has none of these.
- Containers in a box, and the sandbox of Chrome, Flatpak and Bazel: they make user namespaces, which a box refuses.
- `sudo`, `su` and `ping` as a user inside: no program in a box gets more rights than who started it. You are root
  there already. systemd as the init of a box does not run either.
- Boxes find each other over IPv4 alone, also where the machine has IPv6.
- Boxes have the addresses 10.213.0.0/16. If your network has them too, a box does not reach that part of it.
- Nothing updates a box of a distribution by itself: `apt upgrade` or its like from inside.
- This machine and all its boxes have one kernel. A flaw in it is a way out of a box, as with every container.
