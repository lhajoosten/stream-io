import { spawnSync } from "node:child_process";
import { appendFileSync, existsSync } from "node:fs";
import { isAbsolute, join } from "node:path";
import { fileURLToPath } from "node:url";

const sdkVersion = "10.0.26100.0";
const toolset = "14.44";
const compilerVariables = new Set([
  "PATH", "INCLUDE", "EXTERNAL_INCLUDE", "LIB", "LIBPATH", "UNIVERSALCRTSDKDIR",
  "NETFXSDKDIR", "EXTENSIONSDKDIR", "DEVENVDIR", "VSINSTALLDIR",
]);
const compilerVariablePrefixes = /^(?:VC[A-Z]+|VSCMD_[A-Z_]+|VS[0-9]+COMNTOOLS|WINDOWS(?:SDK|LIB)[A-Z]+|UCRT[A-Z]+|FRAMEWORK(?:DIR|VERSION)[A-Z0-9]*)$/;

function captureToolchainVariables() {
  const variables: Record<string, string> = {};
  for (const [name, value] of Object.entries(process.env)) {
    const upper = name.toUpperCase();
    if (value !== undefined && (compilerVariables.has(upper) || compilerVariablePrefixes.test(upper))) {
      variables[upper] = value;
    }
  }
  return variables;
}

function setup() {
  const installerRoot = process.env["ProgramFiles(x86)"];
  const systemRoot = process.env.SystemRoot;
  if (process.platform !== "win32" || !installerRoot || !systemRoot) {
    throw new Error("A Windows system with the Visual Studio Installer is required.");
  }

  const vswhere = join(installerRoot, "Microsoft Visual Studio", "Installer", "vswhere.exe");
  if (!existsSync(vswhere)) {
    throw new Error("Visual Studio Installer's vswhere.exe is required.");
  }
  const discovery = spawnSync(vswhere, [
    "-latest", "-products", "*", "-version", "[17.0,18.0)",
    "-requires", "Microsoft.VisualStudio.Component.VC.Tools.x86.x64",
    "-utf8", "-property", "installationPath",
  ], { encoding: "utf8" });
  if (discovery.error) throw discovery.error;
  const installation = discovery.stdout.trim();
  if (discovery.status !== 0 || !isAbsolute(installation) || /[%^"\r\n]/.test(installation)) {
    throw new Error("Visual Studio 2022 with MSVC 14.44 x64 is required.");
  }

  const vcvars = join(installation, "VC", "Auxiliary", "Build", "vcvarsall.bat");
  const shell = join(systemRoot, "System32", "cmd.exe");
  const command = `"call "${vcvars}" x64 ${sdkVersion} -vcvars_ver=${toolset} >nul && "%STREAM_IO_NODE%" "%STREAM_IO_SETUP%" --capture"`;
  const configured = spawnSync(shell, ["/d", "/s", "/v:off", "/c", command], {
    encoding: "utf8",
    windowsVerbatimArguments: true,
    env: {
      ...process.env,
      STREAM_IO_NODE: process.execPath,
      STREAM_IO_SETUP: fileURLToPath(import.meta.url),
    },
  });
  if (configured.error) throw configured.error;
  if (configured.status !== 0) {
    throw new Error(`The pinned Visual Studio environment setup failed (exit ${configured.status}).`);
  }

  const variables = JSON.parse(configured.stdout) as Record<string, string>;
  if (!/^14\.44\.[0-9]+$/.test(variables.VCTOOLSVERSION) ||
      variables.WINDOWSSDKVERSION !== `${sdkVersion}\\` ||
      variables.VSCMD_ARG_HOST_ARCH !== "x64" || variables.VSCMD_ARG_TGT_ARCH !== "x64" ||
      !variables.VCTOOLSINSTALLDIR || !variables.PATH) {
    throw new Error("Expected MSVC 14.44 x64, x64 target and Windows SDK 10.0.26100.0.");
  }
  console.log(`MSVC ${variables.VCTOOLSVERSION} / Windows SDK ${variables.WINDOWSSDKVERSION}`);
  return variables;
}

function exportToolchain(variables: Record<string, string>) {
  const githubEnv = process.env.GITHUB_ENV;
  const githubPath = process.env.GITHUB_PATH;
  if (!githubEnv || !githubPath) {
    throw new Error("Provide an executable to run with the pinned toolchain.");
  }

  if (Object.values(variables).some(value => /[\r\n]/.test(value))) {
    throw new Error("Unexpected multiline toolchain environment.");
  }
  const existingPaths = new Set((process.env.PATH ?? "").toLowerCase().split(";"));
  const compilerPath = join(variables.VCTOOLSINSTALLDIR, "bin", "Hostx64", "x64").toLowerCase();
  const newPaths = variables.PATH.split(";").filter(path => {
    const lower = path.toLowerCase();
    return lower === compilerPath || !existingPaths.has(lower);
  });
  appendFileSync(githubEnv, Object.entries(variables).map(([name, value]) => `${name}=${value}\n`).join(""));
  // GitHub prepends these paths in reverse order. Keep the compiler ahead of paths added by earlier actions.
  appendFileSync(githubPath, newPaths.reverse().map(path => `${path}\n`).join(""));
}

const [command, ...args] = process.argv.slice(2);
if (command === "--capture") {
  console.log(JSON.stringify(captureToolchainVariables()));
} else {
  try {
    const variables = setup();
    if (command) {
      const env = Object.fromEntries(Object.entries(process.env).map(([name, value]) => [name.toUpperCase(), value]));
      const result = spawnSync(command, args, { env: { ...env, ...variables }, stdio: "inherit" });
      if (result.error) throw result.error;
      process.exitCode = result.status ?? 1;
    } else {
      exportToolchain(variables);
    }
  } catch (error) {
    console.error(error instanceof Error ? error.message : error);
    process.exitCode = 1;
  }
}
