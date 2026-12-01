vim.g.mapleader = " "
vim.g.maplocalleader = " "

require("riceshower.options")
require("riceshower.keymaps")

local lazypath = vim.fn.stdpath("data") .. "/lazy/lazy.nvim"

if vim.fn.isdirectory(lazypath) == 0 then
  vim.fn.system({
    "git",
    "clone",
    "--filter=blob:none",
    "--branch=stable",
    "https://github.com/folke/lazy.nvim.git",
    lazypath,
  })
  if vim.v.shell_error ~= 0 then
    vim.notify("RiceShower Neovim: could not install lazy.nvim; check Git and network", vim.log.levels.ERROR)
    return
  end
end

vim.opt.rtp:prepend(lazypath)

require("lazy").setup("riceshower.plugins", {
  checker = { enabled = false },
  change_detection = { notify = false },
  install = { colorscheme = { "tokyonight" } },
})
