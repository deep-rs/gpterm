# 测试 fixtures 说明

本目录存放原版 deepin-terminal（6.5.22 基线）生成的配置文件样本，用于
`config_compat` / `server_config` / `theme_compat` 测试。**来源与格式必须可追溯到原版**，
不要用本仓当前实现生成的文件当 fixture。

| 文件 | 来源 | 格式 |
| --- | --- | --- |
| `config.conf` | 本机原版（`~/.config/deepin/deepin-terminal/config.conf`，系统 6.5.40 生成，格式与 6.5.22 一致） | DSettings：扁平段 `[basic.interface] theme=…` + 点号段 `[basic.interface.theme] value=…` + 快捷键斜杠段 `[shortcuts/tab/new_tab] value=…` |
| `config-unknown.conf` | `config.conf` 副本 + 合成的前向兼容键（`[basic.interface] legacy_key`、`[future.setting] value`） | 同上，另含未知段/键，用于写回保留测试 |
| `server-config.conf` | 按 `src/remotemanage/serverconfigmanager.cpp` 的 QSettings INI 写出手工构造（假数据） | 分组名 `userName@address@port@serverName`，键 `userName/address/port/Name/GroupName/Command/Path/Encode/Backspace/Del/PrivateKey`，密码不落盘 |
| `command-config.conf` | 按 `src/settings/shortcutmanager.cpp` 的 QSettings 分组手工构造 | 分组名 = 命令名，键 `Command`、可选 `Shortcut` |
| `customTheme.colorscheme` | 本机原版 `~/.config/deepin/deepin-terminal/customTheme.colorscheme` | 原版配色方案：`[Background]/[Foreground]/[ColorN]/[ColorNIntense]/[CustomTheme]` 的 `Color=`/`TitleStyle=` |
| `wininfo-config.conf` | 本机原版 `~/.config/deepin/deepin-terminal/wininfo-config.conf` | QSettings INI：`[General]` 的 `window_width/window_height` |

server-config / command-config 样本中的主机、用户名、私钥路径均为假数据，不含密码。
