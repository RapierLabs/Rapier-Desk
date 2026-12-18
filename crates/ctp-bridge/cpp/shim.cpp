#include "shim.h"

#include "ThostFtdcMdApi.h"
#include "ThostFtdcTraderApi.h"

extern "C" {

const char* ctp_trader_api_version(void) {
    return CThostFtdcTraderApi::GetApiVersion();
}

const char* ctp_md_api_version(void) {
    return CThostFtdcMdApi::GetApiVersion();
}

} // extern "C"
