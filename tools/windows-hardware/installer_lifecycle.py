"""Disposable GitHub Windows runner only. Never run either application."""

from importlib import import_module
import os
from pathlib import Path
import shutil
import subprocess
import sys
from tempfile import TemporaryDirectory
import time

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
build = import_module("windows-hardware.build")
from notices import iscc
from packages import require

OLD = "v0.0.1"
NEW = "hardware-preview-0123456789ab"
FIRST_RUN = "stream-io-first-run.exe"
WINDOW = "stream-io-setup-window.exe"
GUIDE = "Start-Here.txt"
SILENT = ["/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART"]


def compile_tools(work):
    for name in ("icon.ico", "uninstall.cpp", "uninstall.rc", "installer-lifecycle-ui.cpp"):
        shutil.copyfile(HERE / name, work / name)
    build.build_launcher(work)
    subprocess.run(["cl.exe", "/nologo", "/std:c++17", "/utf-8", "/EHsc", "/O2", "/MT",
                    "/W4", "/WX", "/DUNICODE", "/D_UNICODE", "/D_WIN32_WINNT=0x0A00",
                    "/Feprobe.exe", "installer-lifecycle-ui.cpp", "/link", "/MACHINE:X64",
                    "user32.lib"], cwd=work, check=True, timeout=60)


def payload(work, role, tag):
    # A non-executable marker exercises replacement without staging an app.
    files = {FIRST_RUN: f"fixture {role} {tag}".encode(), GUIDE: (HERE / GUIDE).read_bytes()}
    if tag == NEW:
        files[WINDOW] = b"inert icon target"
        for name in build.stage.DESKTOP_PINS.values():
            if name in build.PROGRAMS[role.lower()]:
                files[name] = f"inert {role} {name}".encode()
        files[build.LAUNCHER] = (work / "uninstall.exe").read_bytes()
    return files


def compile_setup(work, role, tag):
    folder = work / role / tag
    folder.mkdir(parents=True)
    for name in build.SETUP_INPUTS:
        shutil.copyfile(HERE / name, folder / name)
    script = "installer.iss"
    if tag == OLD:
        script = "installer-lifecycle-legacy.iss"
        shutil.copyfile(HERE / script, folder / script)
    files = payload(work, role, tag)
    for name, data in files.items():
        (folder / name).write_bytes(data)
    entries = [f'Source: "{name}"; DestDir: "{{app}}"; Flags: ignoreversion\n' for name in sorted(files)]
    (folder / "payload.iss").write_bytes("".join(entries).encode("ascii"))
    subprocess.run([iscc(), f"/DKitRole={role}", f"/DKitTag={tag}", f"/O{folder}", script],
                   cwd=folder, check=True, timeout=60)
    if tag == OLD:
        return folder / f"Stream-IO-{role}-{tag}-windows-x64.exe"
    return folder / build.filename(role.lower(), tag)


class Installation:
    def __init__(self, work, role):
        self.work = work
        self.role = role
        self.app = Path(os.environ["LOCALAPPDATA"]) / "Programs" / f"Stream IO {role}"
        self.menu = Path(os.environ["APPDATA"]) / "Microsoft/Windows/Start Menu/Programs" / f"Stream IO {role}"
        self.key = rf"Software\Microsoft\Windows\CurrentVersion\Uninstall\StreamIOHardware{role}_is1"
        self.marker = self.app / "unmanaged.txt"
        self.launcher = self.app / build.LAUNCHER
        self.legacy = compile_setup(work, role, OLD)
        self.setup = compile_setup(work, role, NEW)

    def registration(self):
        import winreg
        try:
            with winreg.OpenKey(winreg.HKEY_LOCAL_MACHINE, self.key):
                raise ValueError("Unexpected machine-wide registration")
        except FileNotFoundError:
            pass
        try:
            key = winreg.OpenKey(winreg.HKEY_CURRENT_USER, self.key)
        except FileNotFoundError:
            return None
        with key:
            require(winreg.QueryValueEx(key, "UninstallString") ==
                    (f'"{self.app / "unins000.exe"}"', winreg.REG_SZ), "Wrong registered uninstaller")
            tag = winreg.QueryValueEx(key, "DisplayVersion")[0]
            if tag == NEW:
                expected = f"Stream-IO {self.role} {tag} (unsigned hardware preview)"
                require(winreg.QueryValueEx(key, "DisplayName")[0] == expected
                        and winreg.QueryValueEx(key, "DisplayIcon")[0] == str(self.launcher),
                        "Wrong role or icon in Windows Apps")
            return tag

    def clean(self):
        require(not os.path.lexists(self.app) and not os.path.lexists(self.menu)
                and self.registration() is None, f"Expected a clean {self.role} profile")

    def verify(self, tag):
        require(self.registration() == tag, f"Wrong {self.role} version")
        files = payload(self.work, self.role, tag)
        require({p.name for p in self.app.iterdir()} ==
                {*files, self.marker.name, "unins000.exe", "unins000.dat"}, "Unexpected installed files")
        for name, data in files.items():
            require((self.app / name).read_bytes() == data, f"Wrong installed {name}")
        require(self.marker.read_bytes() == b"keep", "Changed unmanaged file")
        removal = f"Uninstall Stream IO {self.role}.lnk" if tag == OLD else "Stream-IO Uninstaller.lnk"
        app_link = "First Run.lnk" if tag == OLD else f"Stream-IO {self.role}.lnk"
        require({p.name for p in self.menu.iterdir()} == {app_link, "Start Here.lnk", removal},
                f"Unexpected {self.role} shortcuts")
        target = self.app / "unins000.exe" if tag == OLD else self.launcher
        self.check_link(removal, target)
        self.check_link(app_link, self.app / FIRST_RUN, icon=self.app / WINDOW if tag == NEW else None)

    def check_link(self, name, target, icon=None):
        # Read the saved shortcut through WSH without executing or resolving its target.
        subprocess.run(["powershell.exe", "-NoProfile", "-NonInteractive", "-Command",
                        "$ErrorActionPreference = 'Stop'\n"
                        "$link = (New-Object -ComObject WScript.Shell).CreateShortcut($env:LINK_PATH)\n"
                        "if ($link.TargetPath -ne $env:LINK_TARGET -or $link.Arguments) "
                        "{ throw 'Wrong shortcut target or arguments' }\n"
                        "if ($env:LINK_ICON) {\n"
                        "  $icon = [Environment]::ExpandEnvironmentVariables($link.IconLocation)\n"
                        "  if ($icon.Replace(', ', ',') -ne ($env:LINK_ICON + ',0') -or "
                        "$link.WorkingDirectory -ne $env:LINK_DIR) { throw 'Wrong app icon or folder' }\n"
                        "}"],
                       env=dict(os.environ, LINK_PATH=str(self.menu / name), LINK_TARGET=str(target),
                                LINK_DIR=str(self.app), LINK_ICON=str(icon) if icon else ""),
                       check=True, timeout=20)

    def probe(self, action):
        file = self.setup if action == "cancel" else self.launcher
        print(f"{self.role} {action}")
        subprocess.run([self.work / "probe.exe", action, self.role, file], check=True, timeout=60)

    def install(self, tag):
        print(f"{self.role} install {tag}")
        installer = self.legacy if tag == OLD else self.setup
        subprocess.run([installer, "/SP-", *SILENT], check=True, timeout=60)
        if tag == OLD:
            self.marker.write_bytes(b"keep")
        self.verify(tag)

    def remove(self):
        self.probe("decline")
        self.verify(NEW)
        subprocess.run([self.launcher, *SILENT], check=True, timeout=15)
        # The launcher exits before Inno removes the managed files.
        deadline = time.monotonic() + 60
        while self.menu.exists() or list(self.app.iterdir()) != [self.marker]:
            require(time.monotonic() < deadline, "Removal timed out")
            time.sleep(0.25)
        require(self.registration() is None and self.marker.read_bytes() == b"keep",
                "Registration remains or unmanaged data changed")
        self.marker.unlink()
        self.app.rmdir()
        self.clean()
        print(f"{self.role} removal OK")


def main():
    require(sys.platform == "win32" and os.environ.get("RUNNER_ENVIRONMENT") == "github-hosted"
            and os.environ.get("RUNNER_OS") == "Windows" and os.environ.get("GITHUB_ACTIONS") == "true",
            "Use the disposable GitHub-hosted Windows lifecycle job")
    data = Path(os.environ["LOCALAPPDATA"]) / "StreamIO"
    require(not os.path.lexists(data), "Expected no existing user data")
    with TemporaryDirectory(dir=os.environ["RUNNER_TEMP"]) as temp:
        work = Path(temp)
        compile_tools(work)
        host = Installation(work, "Host")
        laptop = Installation(work, "Laptop")
        for item in (host, laptop):
            item.clean()
        marker = data / "Pair" / "synthetic.txt"
        marker.parent.mkdir(parents=True)
        marker.write_bytes(b"keep")
        for item in (host, laptop):
            item.probe("cancel")
            item.clean()
            item.install(OLD)
        host.install(NEW)
        laptop.verify(OLD)
        laptop.install(NEW)
        host.remove()
        laptop.verify(NEW)
        laptop.remove()
        require(marker.read_bytes() == b"keep", "Pairing data changed")
        marker.unlink()
        marker.parent.rmdir()
        data.rmdir()
        print("Both roles cancelled, upgraded, declined removal and uninstalled. User files preserved.")


if __name__ == "__main__":
    main()
