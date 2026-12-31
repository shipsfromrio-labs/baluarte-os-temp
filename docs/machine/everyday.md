# Every day

What you do on other systems, and how it goes here. All of it stays after a restart and after an update.

| To | Command |
| --- | --- |
| install a program | [`baluarte box`](programs.md): `apt`, `dnf` and `pacman` are inside a box, not outside |
| type less, or see what comes next | the Tab key, twice for a list. It knows `baluarte` and the commands of the system |
| name the machine | `run0 hostnamectl hostname ship` |
| say where it is | `run0 timedatectl set-timezone America/Sao_Paulo`, and `timedatectl list-timezones` |
| write a file | `nano notes.txt`, or `run0 nano /etc/hosts` |
| see who takes the processor and the memory | `top`, or `systemd-cgtop` for each service and box |
| see how full the disks are | `df -h /var` |
| see what a service said | `journalctl -u sshd`, and `journalctl -f` for everything as it comes |
| see which services failed | `systemctl --failed` |
| see its addresses | `networkctl status` |
| copy files from and to another machine | `scp file ana@ship:`, or `rsync` in a box |
| add somebody | `run0 useradd --create-home bia`, then `run0 passwd bia`. With `--groups wheel` as administrator |
| go on with a shell later | `tmux`, and `tmux attach` after you came back |
| restart, or turn off | `run0 systemctl reboot`, `run0 systemctl poweroff` |

Windows, menus and a desktop are not here: [what this alpha does not do](README.md#what-this-alpha-does-not-do).

## Something that runs by itself at some time

There is no `cron`. systemd does this with two files. This is `/etc/systemd/system/tidy.service`:

```ini
[Service]
Type=oneshot
User=ana
ExecStart=/usr/bin/find /home/ana/downloads -mtime +30 -delete
```

And `/etc/systemd/system/tidy.timer`, which starts it at four each morning, or when the machine is on again:

```ini
[Timer]
OnCalendar=04:00
Persistent=yes

[Install]
WantedBy=timers.target
```

`run0 systemctl enable --now tidy.timer` turns it on, `systemctl list-timers` shows what comes next, and
`journalctl -u tidy` what it said. For once, without a file: `run0 systemd-run --on-active=2h systemctl poweroff`, give
or take a minute.

A program of a box works here too: `ExecStart=/usr/bin/baluarte box run dev -- backup-my-photos`, without the line
`User=`.

## What the system keeps, and what is yours

`/usr` is the system: nobody can write there, and each version brings all of it. `/etc` starts as the system has it. A
file that you change there is yours from then on, and updates leave it alone. `/home`, `/srv` and `/var` are only yours.
`/tmp` is empty after each start.

`image/test_machine_everyday.py` does all of this.
