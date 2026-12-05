#!/bin/sh
set -eu
root=$(CDPATH='' cd -- "$(dirname -- "$0")/.." && pwd)
python3 - "$root" <<'PY'
import pathlib
import re
import sys
import tomllib

root = pathlib.Path(sys.argv[1])
apps = root / "apps"
crow = tomllib.loads((apps / "crow-translate.toml").read_text())
assert crow["id"] == "crow-translate"
assert crow["kind"] == "apt"
assert "crow-translate" in crow["packages"]
assert "command -v crow" in crow["verify_command"][2]

luna = tomllib.loads((apps / "luna-translator.toml").read_text())
assert luna["id"] == "luna-translator"
assert luna["kind"] == "source"
assert luna["source_url"] == "https://github.com/VUILabsAI/Luna-Translator.git"
assert re.fullmatch(r"[0-9a-f]{40}", luna["git_commit"])
assert any("docker compose version" in item for item in luna["prepare_command"])
assert any("docker compose" in item and "up --build -d --wait" in item for item in luna["install_command"])
assert any("127.0.0.1" in item for item in luna["build_command"])
assert any(".env.example" in item for item in luna["install_command"])
assert "root=" in luna["install_command"][1], "the .env recipe runs in a separate shell and must define root"
assert not any("LUNA_API_KEY=" in item and "your" in item.lower() for item in luna["install_command"])

llama = tomllib.loads((apps / "llama-cpp.toml").read_text())
assert llama["id"] == "llama-cpp"
assert llama["kind"] == "source"
assert llama["source_url"] == "https://github.com/ggml-org/llama.cpp.git"
assert re.fullmatch(r"[0-9a-f]{40}", llama["git_commit"])
build = "\\n".join(llama["build_command"])
assert "GGML_CUDA=OFF" in build
assert "GGML_VULKAN=ON" in build
assert "llama-cli" in build and "llama-server" in build
assert "LLAMA_BUILD_EXAMPLES=OFF" in build, "disable unrelated examples so CMake install has no unbuilt example binaries"
assert "LLAMA_TOOLS_INSTALL=OFF" in build, "install only the requested CLI/server runtime"
source_build_test = (root / "tests" / "llama-cpp-source-build.sh").read_text()
assert "LLAMA_BUILD_EXAMPLES=OFF" in source_build_test
assert "LLAMA_TOOLS_INSTALL=OFF" in source_build_test
assert 'for name in llama-cli llama-server' in source_build_test
assert 'install -m 0755 "$source_dir/build/bin/$name"' in source_build_test
assert 'install -m 0644 "$library"' in source_build_test
assert any("spirv-headers" in item for item in llama["prepare_command"]), "Vulkan build must reconcile SPIRV-Headers on every install"
source_build_test = (root / "tests" / "llama-cpp-source-build.sh").read_text()
assert "spirv-headers" in source_build_test, "CI source-build dependency installer must include SPIRV-Headers"
assert "/usr/share/cmake/SPIRV-Headers/SPIRV-HeadersConfig.cmake" in source_build_test
ci = (root / ".github" / "workflows" / "ci.yml").read_text()
assert "apt-cache show" in ci and "spirv-headers" in ci, "Debian CI must check SPIRV-Headers availability"
install = "\\n".join(llama["install_command"])
assert "LLAMA_CPP_HOME" in (root / "scripts" / "llama-cli").read_text()
assert "LLAMA_CPP_HOME" in (root / "scripts" / "llama-server").read_text()
assert "llama-cli" in install and "llama-server" in install
assert "models" in install
assert (root / "scripts" / "luna-translator").is_file()
assert (root / "scripts" / "llama-cli").is_file()
assert (root / "scripts" / "llama-server").is_file()
assert (root / "scripts" / "llama-env.sh").is_file()
wizard = (root / "src" / "commands" / "wizard.rs").read_text()
assert 'choice.value == "llama-cpp"' in wizard
PY
grep -q 'translator-llama.sh' "$root/.github/workflows/ci.yml"
grep -q 'apt-cache show' "$root/.github/workflows/ci.yml"
grep -q 'crow-translate' "$root/.github/workflows/ci.yml"
grep -q 'docker.io' "$root/.github/workflows/ci.yml"
grep -q 'docker-compose' "$root/.github/workflows/ci.yml"
printf '%s\\n' 'Crow Translate, Luna Translator, and llama.cpp integration contracts passed'
