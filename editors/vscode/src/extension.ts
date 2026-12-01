// Thin client: starts `march lsp` and connects VS Code to it over stdio.
import * as vscode from "vscode";
import {
  LanguageClient,
  LanguageClientOptions,
  ServerOptions,
  TransportKind,
} from "vscode-languageclient/node";

let client: LanguageClient | undefined;

function serverOptions(): ServerOptions {
  const config = vscode.workspace.getConfiguration("march");
  const command = config.get<string>("serverPath") || "march";
  const run = { command, args: ["lsp"], transport: TransportKind.stdio };
  return { run, debug: run };
}

/** `march.inlayHints.*`, sent at start and on every change. */
function inlayHints(): { generatedIds: boolean; parameterNames: boolean } {
  const config = vscode.workspace.getConfiguration("march.inlayHints");
  return {
    generatedIds: config.get<boolean>("generatedIds", true),
    parameterNames: config.get<boolean>("parameterNames", true),
  };
}

async function start(context: vscode.ExtensionContext): Promise<void> {
  const clientOptions: LanguageClientOptions = {
    documentSelector: [{ scheme: "file", language: "march" }],
    initializationOptions: { inlayHints: inlayHints() },
    synchronize: {
      // `workspace/didChangeConfiguration` carries `{ march: { … } }`.
      configurationSection: "march",
      fileEvents: vscode.workspace.createFileSystemWatcher("**/{*.march,mod.toml}"),
    },
  };
  client = new LanguageClient("march", "MARCH", serverOptions(), clientOptions);
  try {
    await client.start();
  } catch (err) {
    const path = vscode.workspace.getConfiguration("march").get<string>("serverPath");
    vscode.window.showErrorMessage(
      `Could not start the MARCH language server (\`${path} lsp\`): ${err}. ` +
        "Install `march` or set `march.serverPath`.",
    );
  }
  context.subscriptions.push({ dispose: () => void client?.stop() });
}

async function restart(context: vscode.ExtensionContext): Promise<void> {
  if (client) {
    await client.stop();
    client = undefined;
  }
  await start(context);
}

export async function activate(context: vscode.ExtensionContext): Promise<void> {
  context.subscriptions.push(
    vscode.commands.registerCommand("march.restartServer", () => restart(context)),
    vscode.workspace.onDidChangeConfiguration((e) => {
      if (e.affectsConfiguration("march.serverPath")) {
        void restart(context);
      }
    }),
  );
  await start(context);
}

export async function deactivate(): Promise<void> {
  if (client) {
    await client.stop();
  }
}
