# Services of extensions

Extensions can offer something to the window or to other extensions: speech, language models, search and more. Code GPUI has none of these built in. Without such an extension, the commands on this page find nothing to use.

The extension can send your text or sound to a server. Before that, a question names the extension and what it gets. **Allow Once** counts for this time only. All of this needs a trusted folder.

## Speech

Search the Command Palette for **Speech**.

| Command | What it does |
| --- | --- |
| **Read Selection Aloud** | Reads the selected text |
| **Dictate into Editor** | Listens for up to two minutes. **Finish and Review Dictation** ends it. You see the text and choose **Insert** or **Replace Selection** |
| **Listen for a Keyword Once** | Shows the word that it heard, and does nothing else |
| **Check Live Voice Availability** | Asks the extension whether it has this |
| **Cancel Speech Session** | Stops all of it |

Listening also stops when the window goes to the background. If you change the file or go to another editor, the dictated text is dropped. [Settings](accessibility.md#dictate-and-let-a-selection-be-read-aloud) choose the language and the pause that ends dictation.

## Language models and tools

Extensions can use the language models of other extensions with `vscode.lm`. Code GPUI has no model and no chat. When an extension wants to use a model for the first time, a question names both extensions and the model. **Allow for Session** and **Deny for Session** count until you close the window. Look up what the model costs and what happens to your data.

An extension can also offer tools, which others call with arguments. Each call asks you first. The [example](../examples/language-models) counts the marks TODO and FIXME in a text without a network. Set `chat.extensionTools.enabled` to `false` to turn tools off.

## Search with an extension

**Search: Find with AI Text Provider...** asks an extension to search a folder. You see up to 100 matches and 10 other words to search for. The normal [search](search.md) never leaves your computer.

**Search Settings and Commands with Extension...** does the same for settings and commands. Choosing a result opens Settings or the Command Palette with it. Nothing changes until you do it.

## Compare two texts

**Compare Text Embeddings...** sends two short texts to an extension that knows embeddings, and shows how similar they are. A number near 1 means very similar. The command only uses what you type.

## Inspect an MCP server

An extension can bring a server for the Model Context Protocol. **MCP: List Servers and Inspect Capabilities...** shows which tools, resources and prompts it has. This is all: Code GPUI runs no tool and has no chat to use one in. It doesn't read `mcp.json`.

1. Choose the server and a folder. If the question offers **Resolve**, the extension finds out first how the server starts.
2. Check the program with its arguments and folder, or the address. Values of variables and headers are hidden. A program runs with your rights.
3. Choose **Start Once**. The list appears after the server has stopped again. **MCP: Stop Server Inspection** ends it earlier.

### Sign in to the server

A server at an `https` address can use an [account of an extension](accounts.md), after a question. Or it asks you to sign in on another page:

1. Check the address, the issuer and the permissions.
2. Type the **public client ID** that you have for the server, or choose **Register Public Client** if it offers that. The provider may keep this client. Never type a password there.
3. Type the code that you see on the page of the provider, and choose **Allow Once**.

The sign-in is forgotten after the inspection.

### Sign in with an account of your organization

If your administrator gave you an issuer and a client ID, add them to **User Settings (JSON)**:

```json
{
  "mcp.enterpriseManagedAuth.idp": {
    "issuer": "https://login.example.org",
    "clientId": "organization-public-client"
  }
}
```

Then choose **Enterprise Device Sign-In** when the server asks. Your organization and the server both have to support this. If the server wants a client of its own, choose **Use Public Client** or type its secret into the masked field. Code GPUI asks before it sends the secret and doesn't keep it.

All extensions of the window run in the same process as this sign-in. Use it only with extensions that you trust.

## Names of folders

Two commands are for people who write extensions about edit sessions:

- **Workspace: Copy Canonical URI...** asks an extension for the official address of a file or a folder and copies it.
- **Workspace: Compare Edit Session Identities...** asks whether two folders stand for the same work: completely, partly, not at all, or unknown.

## Downloads

When an extension wants to load a file into its temporary folder, a question shows where the file comes from. **Allow Once** loads one file of up to 16 MiB. It is deleted when you close the app.
