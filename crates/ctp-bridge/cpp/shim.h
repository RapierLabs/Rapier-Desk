#ifndef RAPIER_CTP_SHIM_H
#define RAPIER_CTP_SHIM_H

#ifdef __cplusplus
extern "C" {
#endif

// Returns the version string reported by CThostFtdcTraderApi::GetApiVersion().
const char* ctp_trader_api_version(void);

// Returns the version string reported by CThostFtdcMdApi::GetApiVersion().
const char* ctp_md_api_version(void);

#ifdef __cplusplus
}
#endif

#endif // RAPIER_CTP_SHIM_H
