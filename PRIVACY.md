# Privacy and controls

## Local activity

When you open agentsDash, the collector indexes supported session logs on your computer. Activity records include timestamps, session and account identifiers, project names, file paths, models and token counts. The activity index stores metadata. Monitor and session previews can read text directly from logs and show prompts, responses and branch names. Review screenshots and exports before sharing.

Local state normally lives in `~/Library/Application Support/agentsDash` on macOS and `%APPDATA%\agentsDash` on Windows. Activity history can remain after a source log is deleted. Usage history can include account email addresses. Keep the state folder and exports private.

## Software updates

By default, agentsDash checks GitHub once a day for the latest stable release. In **Settings → General → Software Update**, turn off **Check for updates daily** to stop automatic checks. **Check Now** still works.

For both automatic and manual checks, GitHub receives your IP address and standard request metadata. agentsDash sends no telemetry, device identifiers, account details or session data. It compares versions locally. **Download** and **Release notes** open in your browser. The app never downloads or installs an update in the background.

## Optional GitHub invitation

After 24 hours from your first use of a version that supports this feature, agentsDash may invite you in English to star the project. **Star on GitHub** opens the project in your browser. You decide whether to star it on GitHub. **Never ask again** permanently turns off this invitation on this device. The app stores your preference locally.

## Annual Token Review

Annual summarizes activity from the history on this computer, which can include records from paired computers. **Export PNG** saves the poster locally. It can reveal usage totals, dates and model names. Check the image before sharing it.

The poster includes the public project address and three QR codes generated offline. They contain only public links to the GitHub project and the official macOS and Windows download cards. Exporting does not upload the image or open a website. Selecting the optional link after export opens [agentsDash on GitHub](https://github.com/AlexMax2026/agentsDash) in your browser. The link contains no activity data. Starring the project is a separate action on GitHub.

## Local resources

Resource Optimize inspects your computer when you open its page or turn on its background checks. It reads running processes with their memory and CPU use, local TCP listeners, iOS simulators, disk space and the sizes of known project, package, log and model folders. It reads the command lines of browsers and development tools to recognize them and does not save them. The state folder keeps the latest process scan, your settings and the last 60 actions and alerts. These can include project names and file paths. Results are not sent anywhere.

Background checks, keep awake and automatic cleanup start off. Manual cleanup acts on the items you select and confirm. It can stop processes, shut down simulators and permanently delete compiler caches that were unchanged for seven days. Automatic cleanup is limited to leftover headless browsers and unused test simulators, and never deletes files.

## Network activity

The dashboard can use signed-in clients to check subscription limits in the background. Clients contact their providers. Price refreshes also use the network. Optional model evaluations send requests through the selected provider or client and may incur charges.

Computers stay separate until you pair them in Settings with a temporary code. The connection uses pinned TLS keys. Only pair computers you trust. Paired apps listen on TCP ports 17460–17475 and can forward stored history to other paired computers. Account details can include email addresses. A project folder name or session title may include sensitive information.

The shared record types cover the following data.

Activity, timing and usage without transcript text. Session relationships, titles, branches and folders. Run totals by project and model. Quota readings and reset times. Local account activity. Account details and the latest usage response. Network counts and sizes, without request bodies. Evaluation results and their usage. Saved evaluation references. Published model rates. Your settings, names, prices and completion marks.

The live step setting shares a status label with directly connected computers. Prompts, replies, tool arguments and command output stay on the original computer. The receiver keeps this live status in memory. Evaluation answers, credentials, local resource scans and gateway bodies stay local. Removing a peer blocks future contact with its key. Previously received copies and backups may remain. History backups can include local file names and positions. Protect the folder you choose.

The local gateway starts disabled. When enabled, it forwards routed requests to configured destinations. Its optional Dev capture mode can save complete request and response bodies and visible transcript fields, which can contain secrets. Saved bodies and their keys reside on the same computer. The default retention is seven days with a 512 MiB body budget. Clearing captures leaves the activity index and original transcripts intact.

## Stop monitoring

Closing the window can leave the collector running. Quit from the menu bar or system tray to exit. Stop the collector to suspend indexing and disconnect the gateway. Pausing the view only freezes the display. On Windows you can disable sign-in startup in Settings. On Mac the optional power helper runs with elevated privileges after approval and can be removed in Settings.
