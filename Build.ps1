$ErrorActionPreference='Stop'
Set-Location $PSScriptRoot
cargo build --locked --release
if($LASTEXITCODE){throw 'Error de compilación'}
Copy-Item -LiteralPath target\release\pulse.exe -Destination Pulse.exe -Force
$path="$PWD\Pulse-0.9.0-x64.msi"
@"
.OPTION EXPLICIT
.Set CabinetNameTemplate=pulse.cab
.Set DiskDirectoryTemplate=.
.Set CompressionType=MSZIP
.Set Cabinet=on
.Set Compress=on
Pulse.exe PULSEEXE

"@ | Set-Content cab.ddf -Encoding Ascii
makecab.exe /f cab.ddf | Out-Null
if($LASTEXITCODE){throw 'cab'}
$w=New-Object -ComObject WindowsInstaller.Installer
$db=$w.OpenDatabase($path,3)
function RunSQL([string]$q){try{$view=$db.OpenView($q);$view.Execute();$view.Close()}catch{Write-Host $q;throw}}
function AddTable($name,$spec,$key){
 $script:cols=@();$defs=@()
 foreach($f in $spec.Split(',')){$a,$b=$f.Split(':');$script:cols+=$a;$defs+=('~'+$a+'~ '+$b)}
 RunSQL (("CREATE TABLE ~$name~ ("+($defs -join ',')+" PRIMARY KEY ~$key~)").Replace('~',[char]96))
 $script:tbl=$name
}
function AddRow([object[]]$values){
 $fields=@();$data=@()
 for($i=0;$i -lt $values.Count;$i++){if($null -ne $values[$i]){$fields+=('~'+$script:cols[$i]+'~');if($values[$i] -is [string]){$data+=("'"+$values[$i]+"'")}else{$data+=[string]$values[$i]}}}
 RunSQL (("INSERT INTO ~$script:tbl~ ("+($fields -join ',')+") VALUES ("+($data -join ',')+")").Replace('~',[char]96))
}
AddTable Property 'Property:CHAR(72) NOT NULL,Value:CHAR(0) NOT NULL' Property
AddRow 'ProductName','Pulse'
AddRow 'ProductVersion','0.9.0'
AddRow 'ProductLanguage','1034'
AddRow 'Manufacturer','Pulse'
AddRow 'ProductCode','{14995710-F368-4B8B-9C33-740452298FFE}'
AddRow 'UpgradeCode','{DCC8D5B0-D7AF-44DC-9FC0-5522BA2D0F4C}'
AddRow 'INSTALLLEVEL','1'
AddRow 'ARPNOMODIFY','1'
AddRow 'SecureCustomProperties','PREVIOUS'
AddTable Upgrade 'UpgradeCode:CHAR(38) NOT NULL,VersionMin:CHAR(20),VersionMax:CHAR(20),Language:CHAR(255),Attributes:LONG NOT NULL,Remove:CHAR(255),ActionProperty:CHAR(72) NOT NULL' 'UpgradeCode~,~VersionMin~,~VersionMax~,~Language~,~Attributes'
AddRow '{DCC8D5B0-D7AF-44DC-9FC0-5522BA2D0F4C}','0.6.3','0.9.0',$null,256,$null,'PREVIOUS'
AddTable Registry 'Registry:CHAR(72) NOT NULL,Root:SHORT NOT NULL,Key:CHAR(255) NOT NULL,Name:CHAR(255),Value:CHAR(0),Component_:CHAR(72) NOT NULL' Registry
AddRow 'AutoRun',1,'Software\Microsoft\Windows\CurrentVersion\Run','Pulse07','"[#PULSEEXE]" --tray','Main'
AddTable Directory 'Directory:CHAR(72) NOT NULL,Directory_Parent:CHAR(72),DefaultDir:CHAR(255) NOT NULL' Directory
AddRow 'TARGETDIR',$null,'SourceDir'
AddRow 'LocalAppDataFolder','TARGETDIR','.'
AddRow 'Programs','LocalAppDataFolder','Programs'
AddRow 'APP','Programs','Pulse'
AddRow 'DesktopFolder','TARGETDIR','.'
AddRow 'ProgramMenuFolder','TARGETDIR','.'
AddTable Component 'Component:CHAR(72) NOT NULL,ComponentId:CHAR(38),Directory_:CHAR(72) NOT NULL,Attributes:SHORT NOT NULL,Condition:CHAR(255),KeyPath:CHAR(72)' Component
AddRow 'Main','{69F6EC64-8A68-4E2E-8004-2746445E8681}','APP',256,$null,'PULSEEXE'

AddTable Feature 'Feature:CHAR(38) NOT NULL,Feature_Parent:CHAR(38),Title:CHAR(64),Description:CHAR(255),Display:SHORT,Level:SHORT NOT NULL,Directory_:CHAR(72),Attributes:SHORT NOT NULL' Feature
AddRow 'Pulse',$null,'Pulse',$null,1,1,'APP',0
AddTable FeatureComponents 'Feature_:CHAR(38) NOT NULL,Component_:CHAR(72) NOT NULL' 'Feature_~,~Component_'
AddRow 'Pulse','Main'

AddTable File 'File:CHAR(72) NOT NULL,Component_:CHAR(72) NOT NULL,FileName:CHAR(255) NOT NULL,FileSize:LONG NOT NULL,Version:CHAR(72),Language:CHAR(20),Attributes:SHORT,Sequence:SHORT NOT NULL' File
AddRow 'PULSEEXE','Main','Pulse.exe',([int](Get-Item Pulse.exe).Length),$null,$null,512,1

AddTable Media 'DiskId:SHORT NOT NULL,LastSequence:SHORT NOT NULL,DiskPrompt:CHAR(64),Cabinet:CHAR(255),VolumeLabel:CHAR(32),Source:CHAR(72)' DiskId
AddRow 1,1,$null,'#pulse.cab'
AddTable Shortcut 'Shortcut:CHAR(72) NOT NULL,Directory_:CHAR(72) NOT NULL,Name:CHAR(128) NOT NULL,Component_:CHAR(72) NOT NULL,Target:CHAR(255) NOT NULL,Arguments:CHAR(255),Description:CHAR(255),Hotkey:SHORT,Icon_:CHAR(72),IconIndex:SHORT,ShowCmd:SHORT,WkDir:CHAR(72)' Shortcut
AddRow 'Desktop','DesktopFolder','Pulse','Main','[#PULSEEXE]',$null,'Pulse 0.9.0',$null,$null,$null,1,'APP'
AddRow 'Menu','ProgramMenuFolder','Pulse','Main','[#PULSEEXE]',$null,'Pulse 0.9.0',$null,$null,$null,1,'APP'
AddTable InstallExecuteSequence 'Action:CHAR(72) NOT NULL,Condition:CHAR(255),Sequence:SHORT' Action
$n=100
foreach($act in 'FindRelatedProducts','CostInitialize','FileCost','CostFinalize','InstallValidate','InstallInitialize','RemoveExistingProducts','ProcessComponents','UnpublishFeatures','RemoveShortcuts','RemoveRegistryValues','RemoveFiles','InstallFiles','CreateShortcuts','WriteRegistryValues','RegisterUser','RegisterProduct','PublishFeatures','PublishProduct','InstallFinalize'){AddRow $act,$null,$n;$n+=100}
$v=$db.OpenView('INSERT INTO `_Streams` (`Name`,`Data`) VALUES (?,?)')
$r=$w.CreateRecord(2);$r.StringData(1)='pulse.cab';$r.SetStream(2,"$PWD\pulse.cab");$v.Execute($r);$v.Close()
$si=$db.SummaryInformation(20)
$si.Property(2)='Installation Database'
$si.Property(3)='Pulse'
$si.Property(4)='Pulse'
$si.Property(7)='x64;1034'
$si.Property(9)=[Guid]::NewGuid().ToString('B').ToUpper()
$si.Property(14)=500
$si.Property(15)=10
$si.Persist();$db.Commit()
