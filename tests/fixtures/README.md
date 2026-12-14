# 测试 fixtures 说明

本目录存放用于配置兼容测试的样本文件，供 `config_compat` / `server_config` /
`theme_compat` 测试使用。**样本必须来自真实的历史用户配置，不要用本仓当前实现
生成的文件当 fixture。**

| 文件 | 来源 | 格式 |
| --- | --- | --- |
| `config.conf` | 历史配置样本 | DSettings：扁平段 `[basic.interface] theme=…` + 点号段 `[basic.interface.theme] value=…` + 快捷键斜杠段 `[shortcuts/tab/new_tab] value=…` |
| `config-unknown.conf` | `config.conf` 副本 + 合成的前向兼容键（`[basic.interface] legacy_key`、`[future.setting] value`） | 同上，另含未知段/键，用于写回保留测试 |
| `server-config.conf` | 按 INI 分组格式手工构造（假数据） | 分组名 `userName@address@port@serverName`，键 `userName/address/port/Name/GroupName/Command/Path/Encode/Backspace/Del/PrivateKey`，密码不落盘 |
| `command-config.conf` | 按 INI 分组格式手工构造 | 分组名 = 命令名，键 `Command`、可选 `Shortcut` |
| `customTheme.colorscheme` | 历史配置样本 | 配色方案：`[Background]/[Foreground]/[ColorN]/[ColorNIntense]/[CustomTheme]` 的 `Color=`/`TitleStyle=` |
| `wininfo-config.conf` | 历史配置样本 | INI：`[General]` 的 `window_width/window_height` |

server-config / command-config 样本中的主机、用户名、私钥路径均为假数据，不含密码。
