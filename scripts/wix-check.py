r"""Compila o .wxs de um app numa ref do git com binários falsos: valida o instalador MSI (sintaxe,
Ids, componentes, extensões do WiX) sem o build de release, em segundos.

uso: python -I wix-check.py <repo-do-app> <ref | --worktree> <wxs-relativo> <package.ps1-relativo>
     (--worktree lê o disco em vez de uma ref: é o que o `cargo xtask ci` dos apps usa no Windows)
     WIX_SCOPE=perUser python -I wix-check.py ...   # MSIs com $(var.Scope) (office, sheets, slides)
ex.: python -I wix-check.py C:/Dev/Styx-Studios/local-pdf HEAD packaging/windows/localpdf.wxs packaging/windows/package.ps1

Precisa do WiX v5 do package.ps1 (`dotnet tool install --global wix`, mais as extensões que ele lista).
Não substitui o teste do MSI real: só pega o que quebraria o `wix build` do release.
É proteção contra descuido no gate local (um caminho que sairia do pacote, um arquivo lido de fora), não fronteira
de segurança: quem edita o .wxs também edita o package.ps1 e este script.
"""
import os
import re
import shutil
import struct
import subprocess
import sys
import tempfile
import zlib

repo, ref, wxs_rel, ps1_rel = sys.argv[1:5]


def show(path):
    if ref == "--worktree":  # o disco como está (gate local: inclui o que ainda não foi commitado)
        try:
            return open(os.path.join(repo, path), "rb").read()
        except OSError as e:
            raise subprocess.CalledProcessError(1, ["read", path]) from e
    return subprocess.run(["git", "-C", repo, "show", f"{ref}:{path}"], capture_output=True, check=True).stdout


wxs = show(wxs_rel).decode("utf-8")
ps1 = show(ps1_rel).decode("utf-8", "replace")
work = tempfile.mkdtemp(prefix="wixcheck-")
bindir = os.path.join(work, "bin")
os.makedirs(bindir)
wxs_dir = os.path.join(work, os.path.dirname(wxs_rel))
os.makedirs(wxs_dir, exist_ok=True)
wxs_path = os.path.join(work, wxs_rel)
open(wxs_path, "w", encoding="utf-8").write(wxs)
# Other .wxs the package.ps1 passes to `wix build` with it (pdf: installer-ui.wxs), from the same ref.
extra_wxs = []
for name in sorted(set(re.findall(r"'([\w.-]+\.wxs)'", ps1)) - {os.path.basename(wxs_rel)}):
    rel = os.path.join(os.path.dirname(wxs_rel), name).replace("\\", "/")
    try:
        text = show(rel).decode("utf-8")
    except subprocess.CalledProcessError:
        continue
    path = os.path.join(work, rel)
    open(path, "w", encoding="utf-8").write(text)
    extra_wxs.append(path)
    wxs += text  # its $(var.*) need defines too


def charrefs(v):
    """Numeric XML character references decoded (`&#46;&#46;` is `..` to WiX)."""
    return re.sub(r"&#([xX][0-9a-fA-F]+|[0-9]+);", lambda m: chr(int(m.group(1)[1:], 16) if m.group(1)[0] in "xX" else int(m.group(1))), v)


def no_comments(text):
    return re.sub(r"<!--.*?-->", "", text, flags=re.S)


def attr_values(text):
    """Every attribute value (either quote) of the text without comments, character references decoded."""
    text = no_comments(text)
    return [charrefs(v) for v in re.findall(r'=\s*"([^"]*)"', text) + re.findall(r"=\s*'([^']*)'", text)]


ABSOLUTE = re.compile(r"^\s*([A-Za-z]:|[\\/])")
FORBIDDEN = ("$(env.", "<!DOCTYPE", "<!ENTITY", "<?include", "!(bindpath.")


def escaping_paths(text):
    r"""What would let the .wxs put a file from outside the package into the MSI (or, here, read and write outside
    the temporary folder). None of the suite's .wxs needs any of it, so all of it is refused:
      - anywhere: $(env.*), a DTD or entity (<!DOCTYPE, <!ENTITY), <?include?> (the .wxi is not read) and
        !(bindpath.*);
      - in any attribute value (either quote) and any <?define?>: a `..` segment, an absolute path (C:\, \, \\, /,
        leading spaces too), a variable glued to a dot or to another variable ($(var.D)$(var.D), .$(...), $(...).);
      - a <?define?> whose value is only dots.
    Comments do not count; numeric character references are decoded first."""
    bad = [f"{w} (not allowed in a suite .wxs)" for w in FORBIDDEN if w.lower() in text.lower()]
    nc = no_comments(text)
    defines = [charrefs(d).strip().strip("\"'") for d in re.findall(r"<\?define\s+\w+\s*=\s*(.*?)\s*\?>", nc, re.S)]
    for v in attr_values(text) + defines:
        if ".." in re.split(r"[\\/\s\"'=()]+", v):
            bad.append(f"'..' segment: {v.strip()}")
        if ABSOLUTE.match(v):
            bad.append(f"absolute path: {v.strip()}")
        if re.search(r"\)\$\(|\.\$\(|\)\.", v):
            bad.append(f"variable glued to a dot or to another variable: {v.strip()}")
    for d in defines:
        if re.fullmatch(r"\.+", d):
            bad.append(f"<?define?> that is only dots: {d}")
    return sorted(set(bad))


def fail(lines):
    print(f"{os.path.basename(repo)}: FALHOU - path leaves the package:")
    print("\n".join(f"  {b}" for b in lines))
    shutil.rmtree(work, ignore_errors=True)
    sys.exit(1)


def inside(path):
    """The path, if it stays inside the temporary folder; otherwise the check fails (nothing is written outside)."""
    real, root = os.path.realpath(path), os.path.realpath(work)
    if os.path.commonpath([real, root]) != root:
        fail([f"{path} resolves outside the temporary folder"])
    return path


bad = escaping_paths(wxs)
if bad:
    fail(bad)

# Arquivos que o wxs lê do repo, da mesma ref: os de `$(sys.SOURCEFILEDIR)` (o modelo do "Novo documento" do
# Writer, Sheets e Slides) e os de caminho relativo puro (licença rtf, banner…), só de valores de atributo fora de
# comentário. O que não está no git (gerado pelo package.ps1) fica de fora: aí o wxs usa $(var.*), que vira arquivo
# falso abaixo.
values = attr_values(wxs)
wanted = {m for v in values for m in re.findall(r"\$\(sys\.SOURCEFILEDIR\)([^\"<>$]+)", v)}
wanted |= {v for _attr, v in re.findall(r'\b(Source|SourceFile|Value)\s*=\s*"([^"$:<>]+\.\w{2,5})"', no_comments(wxs))
           if not os.path.isabs(v)}
for rel_inc in sorted(wanted):
    p = os.path.normpath(os.path.join(os.path.dirname(wxs_rel), rel_inc)).replace("\\", "/")
    if p.startswith("..") or os.path.isabs(p):
        fail([f"{rel_inc} resolves outside the repository ({p})"])
    try:
        data = show(p)
    except subprocess.CalledProcessError:
        continue
    target = inside(os.path.join(work, p))
    os.makedirs(os.path.dirname(target), exist_ok=True)
    open(target, "wb").write(data)


def bmp(path):
    # BMP 1x1 válido (a extensão de UI do WiX lê o arquivo).
    data = b"BM" + struct.pack("<IHHI", 58, 0, 0, 54) + struct.pack("<IiiHHIIiiII", 40, 1, 1, 1, 24, 0, 4, 0, 0, 0, 0) + b"\0\0\0\0"
    open(path, "wb").write(data)


def ico(path):
    png = b"\x89PNG\r\n\x1a\n"
    def chunk(t, d):
        return struct.pack(">I", len(d)) + t + d + struct.pack(">I", zlib.crc32(t + d) & 0xFFFFFFFF)
    png += chunk(b"IHDR", struct.pack(">IIBBBBB", 1, 1, 8, 6, 0, 0, 0))
    png += chunk(b"IDAT", zlib.compress(b"\0\0\0\0\0"))
    png += chunk(b"IEND", b"")
    head = struct.pack("<HHH", 0, 1, 1) + struct.pack("<BBBBHHII", 1, 1, 0, 0, 1, 32, len(png), 22)
    open(path, "wb").write(head + png)


def dummy(path):
    path = inside(path)
    os.makedirs(os.path.dirname(path), exist_ok=True)
    low = path.lower()
    if low.endswith(".bmp"):
        bmp(path)
    elif low.endswith(".ico"):
        ico(path)
    elif low.endswith(".rtf"):
        open(path, "w").write(r"{\rtf1\ansi x}")
    else:
        open(path, "wb").write(b"MZ")


defines = {}
for name in set(re.findall(r"\$\(var\.(\w+)\)", wxs)):
    if name == "Scope":
        defines[name] = os.environ.get("WIX_SCOPE", "perMachine")
        continue
    if name.lower() in ("version", "productversion", "msiversion"):
        defines[name] = "1.0.0"
        continue
    if re.search(r"\$\(var\." + name + r"\)[\\/]", "\n".join(values)):
        d = os.path.join(work, "dir-" + name)
        os.makedirs(d, exist_ok=True)
        defines[name] = d
        for rel in re.findall(r"\$\(var\." + name + r"\)[\\/]([^\"<>\n]+)", "\n".join(values)):
            if "*" in rel:
                # <Files Include="$(var.X)\**">: one file under the folder is enough.
                base = rel.split("*")[0].rstrip("\\/")
                dummy(os.path.join(d, base.replace("\\", os.sep), "placeholder.txt"))
            else:
                dummy(os.path.join(d, rel.replace("\\", os.sep)))
    else:
        ext = ".bmp" if "bmp" in name.lower() else ".ico" if "icon" in name.lower() else ".rtf" if "licen" in name.lower() else ".bin"
        f = os.path.join(work, name + ext)
        dummy(f)
        defines[name] = f

exts = re.findall(r"WixToolset\.\w+\.wixext", ps1)
ver = (re.findall(r"\$WixVersion\s*=\s*'([^']+)'", ps1) or ["5.0.2"])[0]
cmd = ["wix", "build", wxs_path, *extra_wxs, "-arch", "x64", "-culture", "en-us", "-o", os.path.join(work, "out.msi")]
for e in sorted(set(exts)):
    cmd += ["-ext", f"{e}/{ver}"]
for k, v in defines.items():
    cmd += ["-d", f"{k}={v}"]
r = subprocess.run(cmd, capture_output=True, text=True, cwd=wxs_dir)
out = (r.stdout + r.stderr).strip()
print(f"{os.path.basename(repo)}: {'OK' if r.returncode == 0 else 'FALHOU'}")
if r.returncode != 0 or "warning" in out.lower():
    print("\n".join(l for l in out.splitlines() if "error" in l.lower() or "warning" in l.lower())[:3000])
shutil.rmtree(work, ignore_errors=True)
sys.exit(r.returncode)
