@echo off
"C:\Android\Sdk\ndk\27.2.12479018\toolchains\llvm\prebuilt\windows-x86_64\bin\clang.exe" --target=i686-linux-android9 -Wl,-z,defs %*

