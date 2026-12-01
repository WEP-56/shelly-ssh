@echo off
rem comment
:: also a comment
set "VAR=value %OTHER%"
for %%i in (*.txt) do echo %%i !VAR!
