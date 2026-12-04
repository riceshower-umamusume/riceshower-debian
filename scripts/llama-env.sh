#!/bin/sh
_llama_home="$HOME/.local/opt/noctalia-apps/llama-cpp"
export LLAMA_CPP_HOME="${LLAMA_CPP_HOME:-$_llama_home}"
export LLAMA_CPP_MODELS="${LLAMA_CPP_MODELS:-$HOME/.local/share/llama.cpp/models}"
export PATH="$HOME/.local/bin:$PATH"
unset _llama_home
