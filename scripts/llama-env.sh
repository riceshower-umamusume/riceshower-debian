#!/bin/sh
if [ -n "${BASH_VERSION:-}" ] || [ -n "${ZSH_VERSION:-}" ]; then
  _llama_env_file="${BASH_SOURCE[0]:-${(%):-%x}}"
else
  _llama_env_file="$0"
fi
_llama_home="${HOME}/.local/opt/noctalia-apps/llama-cpp"
export LLAMA_CPP_HOME="${LLAMA_CPP_HOME:-$_llama_home}"
export LLAMA_CPP_MODELS="${LLAMA_CPP_MODELS:-${HOME}/.local/share/llama.cpp/models}"
export PATH="${HOME}/.local/bin:$PATH"
unset _llama_env_file _llama_home
