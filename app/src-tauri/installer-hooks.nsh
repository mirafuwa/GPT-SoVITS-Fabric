; GPT-SoVITS Fabric —— NSIS 安装器钩子
;
; Tauri 的自定义 NSIS 模板（nsis-installer.nsi）本来就做的事，这里不要重复做：
;   - 目录选择页（正常安装显示，OTA 静默安装自动跳过）
;   - 优先读取 HKCU\Software\Mirafuwa\GPT-SoVITS Fabric，读不到再回退读取旧发行商
;     HKCU\Software\Turing-Mirror\GPT-SoVITS Fabric（及小写 turingmirror），再写入新键并清理旧键
;   - 默认装到 %LOCALAPPDATA%\GPT-SoVITS Fabric，不要管理员权限
;   - 按打包清单删除随包文件（RMDir 不带 /r，事后下载的东西它不认识）
;
; 这里只补模板做不到的一件事：**清事后下载/生成的残留**。Runtime 是几个 GB
; 的 Python 环境、pretrained_models 是几百 MB 底模，两者都不在打包清单里，
; 模板卸载完会原样留在盘上。训练产物在 User_Data\train 下，跟着「是否保留
; 用户数据」一起走。

Var KeepUserData

!macro NSIS_HOOK_PREINSTALL
  ; 装新版之前先停掉旧版留下的进程。不停的话 Runtime\pythonw.exe 还攥着
  ; DLL，覆盖安装会写不进去，用户看到的是「安装失败」而不是「请先退出」。
  ; 只按 ExecutablePath 前缀匹配 $INSTDIR —— 绝不 taskkill pythonw，
  ; 那会误伤用户开着的别的 Python 程序。
  IfSilent skip_preinstall_kill
  nsExec::ExecToLog 'powershell.exe -NoProfile -WindowStyle Hidden -ExecutionPolicy Bypass -Command "$$p = [IO.Path]::GetFullPath(''$INSTDIR''); Get-CimInstance Win32_Process | ForEach-Object { $$e = [string]$$_.ExecutablePath; if ($$e -and $$e.StartsWith($$p, [StringComparison]::OrdinalIgnoreCase)) { Stop-Process -Id $$_.ProcessId -Force -ErrorAction SilentlyContinue } }"'
  Sleep 500
  skip_preinstall_kill:
!macroend

!macro NSIS_HOOK_POSTINSTALL
  ; Register the local capability manifest without starting the interface.
  nsExec::ExecToLog '"$INSTDIR\${MAINBINARYNAME}.exe" --register-api --product-root "$INSTDIR"'
  ; 安装目录的注册表键由 Tauri 模板自己写（WriteRegStr SHCTX MANUPRODUCTKEY），
  ; 这里不用重复写。重复写反而危险：写歪一个字符，下次 OTA 就找不到安装目录，
  ; 当成全新安装落到 %LOCALAPPDATA%，用户几个 GB 的运行时要重下一遍。
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  ; 默认保留用户数据。OTA / 被动升级把 /UPDATE、/P 传给卸载器时整段跳过 ——
  ; 升级不该问用户要不要删自己的角色。
  StrCpy $KeepUserData 1
  StrCmp $UpdateMode 1 skip_uninst_kill
  StrCmp $PassiveMode 1 skip_uninst_kill

  ; 确认页勾了「同时删除用户数据」就不再问；没勾则弹窗让用户选。
  StrCmp $DeleteAppDataCheckboxState 1 uninst_force_delete_data
  IfSilent skip_uninst_prompt
    MessageBox MB_YESNO|MB_ICONQUESTION "是否保留用户数据（角色、训练产物、合成结果、设置）？$\r$\n$\r$\n选「是」将保留整个 User_Data（含训练了几小时的实验），下次安装后可继续使用。$\r$\n选「否」将连同这些一起删除。$\r$\n$\r$\n无论选哪个，下载的 Runtime 运行环境与底模都会一并清除（几个 GB）。" IDYES skip_uninst_prompt
    StrCpy $KeepUserData 0
    Goto skip_uninst_prompt
  uninst_force_delete_data:
    StrCpy $KeepUserData 0
  skip_uninst_prompt:

  ; 停掉安装目录里的进程，否则 Runtime\pythonw.exe 还攥着 DLL，
  ; 后面 RMDir 会剩半截。同样只按 $INSTDIR 前缀匹配。
  nsExec::ExecToLog 'powershell.exe -NoProfile -WindowStyle Hidden -ExecutionPolicy Bypass -Command "$$p = [IO.Path]::GetFullPath(''$INSTDIR''); Get-CimInstance Win32_Process | ForEach-Object { $$e = [string]$$_.ExecutablePath; if ($$e -and $$e.StartsWith($$p, [StringComparison]::OrdinalIgnoreCase)) { Stop-Process -Id $$_.ProcessId -Force -ErrorAction SilentlyContinue } }"'
  Sleep 800
  skip_uninst_kill:
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
  ; 模板已经按清单删完随包文件。这里只清事后下载/生成的残留。
  ; **不要 RMDir /r "$INSTDIR"**：用户万一装到 D:\ 这种宽目录，
  ; 递归删会把同盘别的东西一起带走。逐个点名，最后用不带 /r 的 RMDir
  ; 收尾 —— 目录空了才删，还有东西就留着。
  StrCmp $UpdateMode 1 skip_uninst_clean
  StrCmp $PassiveMode 1 skip_uninst_clean

  ; 首启补全下来的 Python 运行环境，几个 GB。
  RMDir /r "$INSTDIR\Runtime"
  RMDir /r "$INSTDIR\runtime"
  ; 底模：hubert / roberta / s1v3 / v2ProPlus 的 s2G+s2D / sv，几百 MB。
  RMDir /r "$INSTDIR\pretrained_models"
  ; 上游 japanese.py 会往这里编译日文用户词典。
  RMDir /r "$INSTDIR\TEMP"
  ; OTA 换过 frontend 之后哈希文件名和清单对不上，模板删不干净。
  RMDir /r "$INSTDIR\frontend"

  StrCmp $KeepUserData 1 skip_uninst_userdata
    RMDir /r "$INSTDIR\User_Data"
    RMDir /r "$INSTDIR\UserData"
  skip_uninst_userdata:

  Delete "$INSTDIR\ffmpeg.exe"
  Delete "$INSTDIR\ffprobe.exe"
  Delete "$INSTDIR\package_meta.json"
  RMDir "$INSTDIR"
  skip_uninst_clean:
!macroend
