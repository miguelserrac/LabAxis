# Arranca LabAxis, recorre sus módulos por MCP y mide arranque, memoria y consumo.
param([string]$Exe = 'target/release/LabAxis.exe', [string]$Out = 'smoke', [string]$Case = 'LabAxis')
$ErrorActionPreference = 'Stop'
$Exe = (Resolve-Path $Exe).Path
$Out = (New-Item -ItemType Directory -Force $Out).FullName
$port = 47999
$env:LABAXIS_CONFIG_DIR = Join-Path $Out 'config'
New-Item -ItemType Directory -Force $env:LABAXIS_CONFIG_DIR | Out-Null
@{ enabled = $true; port = $port; token = 'prueba'; folders = @($Out) } | ConvertTo-Json |
  Set-Content (Join-Path $env:LABAXIS_CONFIG_DIR 'mcp.json')

function Invoke-Tool([string]$Name, [hashtable]$Arguments = @{}) {
  $body = @{ jsonrpc = '2.0'; id = 1; method = 'tools/call'; params = @{ name = $Name; arguments = $Arguments } }
  $r = Invoke-RestMethod "http://127.0.0.1:$port/mcp" -Method Post -ContentType 'application/json' -TimeoutSec 90 `
    -Headers @{ Authorization = 'Bearer prueba'; Accept = 'application/json, text/event-stream' } `
    -Body ($body | ConvertTo-Json -Depth 20)
  if ($r.error) { throw "${Name}: $($r.error.message)" }
  if ($r.result.isError) { throw "${Name}: $($r.result.content[0].text)" }
  if ($Name -eq 'capture_view') { return $r.result.content[0] }
  $r.result.structuredContent
}

function Assert([bool]$Ok, [string]$Text) { if (-not $Ok) { throw $Text } }

function Save-Screen([string]$Name) {
  Add-Type -AssemblyName System.Windows.Forms, System.Drawing
  $b = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
  $bmp = New-Object System.Drawing.Bitmap $b.Width, $b.Height
  [System.Drawing.Graphics]::FromImage($bmp).CopyFromScreen($b.Location, [System.Drawing.Point]::Empty, $b.Size)
  $bmp.Save((Join-Path $Out "$Name.png"))
}

$report = @("$Case · $([Environment]::OSVersion.VersionString)")
function Start-App {
  $clock = [Diagnostics.Stopwatch]::StartNew()
  $p = Start-Process $Exe -PassThru
  $window = $null
  while ($true) {
    if ($p.HasExited) { throw "LabAxis terminó al arrancar con el código $($p.ExitCode)" }
    $p.Refresh()
    if ($null -eq $window -and $p.MainWindowHandle -ne 0) { $window = $clock.ElapsedMilliseconds }
    try {
      $c = [Net.Sockets.TcpClient]::new()
      $c.Connect('127.0.0.1', $port)
      $c.Dispose()
      if ($null -ne $window) { break }
    } catch { }
    if ($clock.Elapsed.TotalSeconds -gt 60) { throw 'LabAxis no respondió en 60 segundos' }
    Start-Sleep -Milliseconds 15
  }
  $script:report += '{0,-34} {1,6:N0} ms hasta ver la ventana' -f 'Arranque', $window
  $p
}

$app = Start-App
try {
  function Measure-App([string]$Name) {
    $app.Refresh()
    $script:report += '{0,-34} {1,6:N0} MB residente {2,6:N0} MB privada' -f $Name, ($app.WorkingSet64 / 1MB), ($app.PrivateMemorySize64 / 1MB)
  }
  # Un segundo arranque, con los archivos ya en la caché del sistema.
  Start-Sleep 3
  $app.Kill(); $app.WaitForExit()
  Start-Sleep 1
  $app = Start-App
  Start-Sleep 5
  Measure-App 'Ejemplo inicial'
  Save-Screen 'inicio'
  $cpu = $app.TotalProcessorTime
  Start-Sleep 5
  $app.Refresh()
  $idle = ($app.TotalProcessorTime - $cpu).TotalMilliseconds / 50
  $report += '{0,-34} {1,6:N1} % de un núcleo' -f 'Consumo en reposo', $idle
  Assert ($idle -lt 10) "La ventana en reposo consume un $idle % de un núcleo"

  Invoke-Tool new_project @{ discard_changes = $true } | Out-Null
  Start-Sleep 2
  Measure-App 'Proyecto vacío'

  # Buscar, definir, resolver, representar y capturar.
  $found = Invoke-Tool search_species @{ query = 'fosfato' }
  Assert (($found | ConvertTo-Json -Depth 9) -match 'Na2HPO4') 'No se encuentra el fosfato'
  $s = Invoke-Tool define_system @{ title = 'Tampón'; substances = @(
    @{ name = 'KH2PO4'; concentration_mol_l = 0.025 }, @{ name = 'Na2HPO4'; concentration_mol_l = 0.025 }) }
  $r = Invoke-Tool solve_equilibrium
  Assert ($r.status -eq 'verified' -and $r.ph -gt 6.7 -and $r.ph -lt 7.0) "pH inesperado: $($r.ph) ($($r.status))"
  Assert ($r.constants.Count -gt 0) 'La respuesta no trae las constantes'
  Invoke-Tool speciation_diagram @{ quantity = 'fraction'; target = 'PO4-3'; variable = 'ph'; from = 0; to = 14 } | Out-Null
  Invoke-Tool show_plot @{ module = 'diagrams'; plot = 'curves' } | Out-Null
  Start-Sleep 2
  Save-Screen 'fosfato'
  $png = [Convert]::FromBase64String((Invoke-Tool capture_view).data)
  Assert ($png.Length -gt 10000) 'La captura está vacía'
  [IO.File]::WriteAllBytes((Join-Path $Out 'captura.png'), $png)

  # Un proyecto grande: Pourbaix con sólidos y una cinética rígida.
  Invoke-Tool load_example @{ id = 'iron_pourbaix'; discard_changes = $true } | Out-Null
  $p = Invoke-Tool pourbaix_diagram @{ element = 'Fe'; resolution = 512 }
  Assert ($p.status -ne 'no_solution') 'El diagrama de Pourbaix no tiene solución'
  Invoke-Tool update_system @{ substances = @(
    @{ name = 'FeCl3'; concentration_mol_l = 0.001 }, @{ name = 'CuSO4'; concentration_mol_l = 0.001 },
    @{ name = 'ZnCl2'; concentration_mol_l = 0.001 }, @{ name = 'Na2CO3'; concentration_mol_l = 0.01 },
    @{ name = 'Na2HPO4'; concentration_mol_l = 0.001 }) } | Out-Null
  Invoke-Tool speciation_diagram @{ quantity = 'log_c'; variable = 'ph'; from = 0; to = 14; points = 500 } | Out-Null
  Invoke-Tool show_plot @{ module = 'diagrams'; plot = 'curves' } | Out-Null
  Start-Sleep 4
  Measure-App 'Proyecto grande (500 puntos)'
  Save-Screen 'grande'

  # Ejemplos de todos los módulos.
  $examples = (Invoke-Tool load_example).examples
  Assert ($examples.Count -ge 12) 'Faltan ejemplos'
  foreach ($e in $examples) {
    $v = Invoke-Tool load_example @{ id = $e.id; discard_changes = $true }
    Assert ($v.status -in 'verified', 'warnings') "$($e.id): $($v.status)"
  }
  Start-Sleep 2
  Measure-App 'Tras abrir todos los ejemplos'

  # Archivos: guardar, exportar, no sobrescribir, deshacer y abrir.
  Invoke-Tool load_example @{ id = 'acetic_titration'; discard_changes = $true } | Out-Null
  $project = Join-Path $Out 'prueba.labaxis'
  Invoke-Tool save_project @{ path = $project; overwrite = $true } | Out-Null
  foreach ($f in @('export_plot', 'png'), @('export_plot', 'svg'), @('export_data', 'csv'), @('export_data', 'json'), @('export_report', 'html')) {
    $file = Join-Path $Out "prueba.$($f[1])"
    Invoke-Tool $f[0] @{ path = $file; overwrite = $true } | Out-Null
    Assert ((Get-Item $file).Length -gt 500) "Archivo $($f[1]) vacío"
  }
  $refused = $false
  try { Invoke-Tool export_report @{ path = (Join-Path $Out 'prueba.html') } | Out-Null } catch { $refused = $true }
  Assert $refused 'Se ha sobrescrito un archivo sin permiso'
  $refused = $false
  try { Invoke-Tool export_report @{ path = 'C:\Windows\Temp\fuera.html' } | Out-Null } catch { $refused = $true }
  Assert $refused 'Se ha escrito fuera de las carpetas permitidas'
  Invoke-Tool simulate_titration @{ end_volume_ml = 40 } | Out-Null
  Invoke-Tool undo | Out-Null
  $v = Invoke-Tool open_project @{ path = $project }
  Assert ($v.status -eq 'verified') "El proyecto guardado se abre con el estado $($v.status)"
  Start-Sleep 2
  Save-Screen 'valoracion'

  # Sin token no se entra, y el puente stdio funciona.
  $code = (Invoke-WebRequest "http://127.0.0.1:$port/mcp" -Method Post -Body '{}' -ContentType 'application/json' -SkipHttpErrorCheck).StatusCode
  Assert ($code -eq 401) "Sin token responde $code"
  $bridge = Join-Path (Split-Path $Exe) 'labaxis-mcp.exe'
  $lines = @(
    '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"prueba","version":"1"}}}'
    '{"jsonrpc":"2.0","method":"notifications/initialized"}'
    '{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"molar_mass","arguments":{"formula":"CuSO4·5H2O"}}}')
  $start = [Diagnostics.ProcessStartInfo]::new($bridge)
  $start.RedirectStandardInput = $true
  $start.RedirectStandardOutput = $true
  $start.StandardInputEncoding = [Text.UTF8Encoding]::new($false)
  $start.StandardOutputEncoding = [Text.UTF8Encoding]::new($false)
  $b = [Diagnostics.Process]::Start($start)
  try {
    $answers = foreach ($l in $lines) {
      $b.StandardInput.WriteLine($l)
      $b.StandardInput.Flush()
      if ($l -match '"id"') {
        $t = $b.StandardOutput.ReadLineAsync()
        Assert ($t.Wait(30000)) 'El puente stdio no responde'
        $t.Result
      }
    }
  } finally { if (-not $b.HasExited) { $b.Kill() } }
  Assert (($answers -join ' ') -match '249\.677') "Respuesta inesperada del puente: $answers"

  $report += '{0,-34} {1,6:N1} MB' -f 'LabAxis.exe', ((Get-Item $Exe).Length / 1MB)
  $report += '{0,-34} {1,6:N1} MB' -f 'labaxis-mcp.exe', ((Get-Item $bridge).Length / 1MB)
  if ($app.HasExited) { throw 'LabAxis se cerró durante la prueba' }

  # Al cerrar la ventana el proceso termina.
  $app.CloseMainWindow() | Out-Null
  if (-not $app.WaitForExit(10000)) { Save-Screen 'cierre'; throw 'LabAxis no se cierra' }
} catch {
  Save-Screen 'error'
  throw
} finally {
  if (-not $app.HasExited) { $app.Kill() }
  $report | Tee-Object (Join-Path $Out 'medidas.txt')
}
