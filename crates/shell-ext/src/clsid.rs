use windows::core::GUID;

/// TagShell Property Sheet Extension (IShellPropSheetExt)
pub const CLSID_PROP_SHEET: GUID = GUID::from_u128(0x8E5A4F10_9B2C_4D3E_8F1A_110000000001);
pub const CLSID_PROP_SHEET_STR: &str = "{8E5A4F10-9B2C-4D3E-8F1A-110000000001}";

/// TagShell Windows 11 Modern Context Menu (IExplorerCommand)
pub const CLSID_EXPLORER_COMMAND: GUID = GUID::from_u128(0x8E5A4F10_9B2C_4D3E_8F1A_110000000002);
pub const CLSID_EXPLORER_COMMAND_STR: &str = "{8E5A4F10-9B2C-4D3E-8F1A-110000000002}";

/// TagShell Property Handler (IPropertyStore + IInitializeWithStream)
pub const CLSID_PROP_HANDLER: GUID = GUID::from_u128(0x8E5A4F10_9B2C_4D3E_8F1A_110000000003);
pub const CLSID_PROP_HANDLER_STR: &str = "{8E5A4F10-9B2C-4D3E-8F1A-110000000003}";

/// TagShell Cover Art Thumbnail Provider (IThumbnailProvider + IInitializeWithStream)
pub const CLSID_THUMBNAIL_PROVIDER: GUID = GUID::from_u128(0x8E5A4F10_9B2C_4D3E_8F1A_110000000004);
pub const CLSID_THUMBNAIL_PROVIDER_STR: &str = "{8E5A4F10-9B2C-4D3E-8F1A-110000000004}";

/// TagShell Rich InfoTip Tooltip Handler (IQueryInfo + IPersistFile)
pub const CLSID_INFOTIP_HANDLER: GUID = GUID::from_u128(0x8E5A4F10_9B2C_4D3E_8F1A_110000000005);
pub const CLSID_INFOTIP_HANDLER_STR: &str = "{8E5A4F10-9B2C-4D3E-8F1A-110000000005}";
