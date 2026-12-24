; HasaraMd setup. Built by:  ./build.ps1 -Installer
; Installs for the current user, without admin rights.
#ifndef AppVersion
  #error Build with ./build.ps1 -Installer
#endif
#define AppName "HasaraMd"
#define Root "..\.."

[Setup]
AppId={{B3D6A7F2-4C19-4E0B-A5D8-61F07C2E9A34}
AppName={#AppName}
AppVersion={#AppVersion}
AppVerName={#AppName} {#AppVersion}
AppPublisher=HasaraSoft
VersionInfoVersion={#AppVersion}
VersionInfoDescription={#AppName} Setup
DefaultDirName={localappdata}\Programs\{#AppName}
DisableProgramGroupPage=yes
DisableDirPage=auto
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0.17763
; Never close a running copy: it may hold unsaved edits. Ask the user instead.
AppMutex=HasaraMd.Running
CloseApplications=no
SetupIconFile={#Root}\assets\HasaraMd.ico
UninstallDisplayIcon={app}\HasaraMd.exe
UninstallDisplayName={#AppName}
WizardStyle=modern
WizardSmallImageFile=wizard-small-55.bmp,wizard-small-110.bmp
WizardImageFile=wizard-164.bmp,wizard-328.bmp
Compression=lzma2/max
SolidCompression=yes
OutputDir={#Root}\dist
OutputBaseFilename={#AppName}-{#AppVersion}-setup
ChangesAssociations=yes

[Languages]
Name: "en"; MessagesFile: "compiler:Default.isl"
Name: "ar"; MessagesFile: "compiler:Languages\Arabic.isl"

[CustomMessages]
en.OpenWith=Add to the "Open with" menu for Markdown files
ar.OpenWith=إضافة إلى قائمة "فتح باستخدام" لملفات Markdown
en.Integration=Windows integration:
ar.Integration=التكامل مع ويندوز:
en.RemoveSettings=Do you also want to delete your HasaraMd settings and recent files list?%n%nYour Markdown files are not affected.
ar.RemoveSettings=هل تريد أيضًا حذف إعدادات HasaraMd وقائمة الملفات الأخيرة؟%n%nلن تتأثر ملفات Markdown الخاصة بك.
en.NeedWebView=HasaraMd needs the Microsoft Edge WebView2 Runtime, which was not found on this PC.%n%nOpen Microsoft's download page now? You can finish this setup either way.
ar.NeedWebView=يحتاج HasaraMd إلى Microsoft Edge WebView2 Runtime، وهو غير موجود على هذا الجهاز.%n%nهل تريد فتح صفحة التنزيل من مايكروسوفت الآن؟ يمكنك إكمال التثبيت في كلتا الحالتين.

[Tasks]
Name: "openwith"; Description: "{cm:OpenWith}"; GroupDescription: "{cm:Integration}"
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
Source: "{#Root}\dist\HasaraMd.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Root}\dist\WebView2Loader.dll"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Root}\dist\THIRD-PARTY-NOTICES.txt"; DestDir: "{app}"; Flags: ignoreversion
#if FileExists(Root + "\LICENSE")
Source: "{#Root}\LICENSE"; DestDir: "{app}"; DestName: "LICENSE.txt"; Flags: ignoreversion
#endif

[Icons]
Name: "{autoprograms}\{#AppName}"; Filename: "{app}\HasaraMd.exe"
Name: "{autodesktop}\{#AppName}"; Filename: "{app}\HasaraMd.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\HasaraMd.exe"; Parameters: "--register --quiet"; Tasks: openwith; Flags: runhidden
Filename: "{app}\HasaraMd.exe"; Parameters: "--unregister --quiet"; Tasks: not openwith; Flags: runhidden
Filename: "{app}\HasaraMd.exe"; Description: "{cm:LaunchProgram,{#AppName}}"; Flags: nowait postinstall skipifsilent

[UninstallRun]
Filename: "{app}\HasaraMd.exe"; Parameters: "--unregister --quiet"; Flags: runhidden; RunOnceId: "Unregister"

[UninstallDelete]
; Browser cache of the embedded WebView2; never contains documents.
Type: filesandordirs; Name: "{localappdata}\HasaraMd\WebView2"
Type: dirifempty; Name: "{localappdata}\HasaraMd"

[Code]
const
  WebViewKey = 'Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}';

function HasWebView2: Boolean;
var
  V: String;
begin
  Result := (RegQueryStringValue(HKLM, 'SOFTWARE\WOW6432Node\' + WebViewKey, 'pv', V)
    or RegQueryStringValue(HKCU, 'Software\' + WebViewKey, 'pv', V)) and (V <> '') and (V <> '0.0.0.0');
end;

function InitializeSetup: Boolean;
var
  Err: Integer;
begin
  Result := True;
  if not HasWebView2 then
    if SuppressibleMsgBox(CustomMessage('NeedWebView'), mbConfirmation, MB_YESNO, IDNO) = IDYES then
      ShellExec('open', 'https://developer.microsoft.com/microsoft-edge/webview2/consumer/', '', '', SW_SHOWNORMAL, ewNoWait, Err);
end;

procedure CurUninstallStepChanged(Step: TUninstallStep);
begin
  if (Step = usPostUninstall) and DirExists(ExpandConstant('{userappdata}\HasaraMd')) then
    if SuppressibleMsgBox(CustomMessage('RemoveSettings'), mbConfirmation, MB_YESNO or MB_DEFBUTTON2, IDNO) = IDYES then
    begin
      DelTree(ExpandConstant('{userappdata}\HasaraMd'), True, True, True);
      DelTree(ExpandConstant('{localappdata}\HasaraMd'), True, True, True);  { unsaved drafts }
    end;
end;
