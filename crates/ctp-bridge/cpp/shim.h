#ifndef RAPIER_CTP_SHIM_H
#define RAPIER_CTP_SHIM_H

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef struct CtpTraderHandle CtpTraderHandle;
typedef struct CtpMdHandle CtpMdHandle;

/* ---- Common & Response Structs (pure C ABI) ---- */

typedef struct CtpRspInfo {
    int32_t error_id;
    const char* error_msg;
} CtpRspInfo;

typedef struct CtpRspAuthenticate {
    const char* broker_id;
    const char* user_id;
    const char* app_id;
    char app_type;
} CtpRspAuthenticate;

typedef struct CtpRspUserLogin {
    const char* trading_day;
    const char* login_time;
    const char* broker_id;
    const char* user_id;
    const char* system_name;
    int32_t front_id;
    int32_t session_id;
    const char* max_order_ref;
    const char* shfe_time;
    const char* dce_time;
    const char* czce_time;
    const char* ffex_time;
    const char* ine_time;
    const char* gfex_time;
} CtpRspUserLogin;

typedef struct CtpUserPasswordUpdate {
    const char* broker_id;
    const char* user_id;
} CtpUserPasswordUpdate;

typedef struct CtpSettlementInfo {
    const char* trading_day;
    int32_t settlement_id;
    const char* broker_id;
    const char* investor_id;
    int32_t sequence_no;
    const char* content;
} CtpSettlementInfo;

typedef struct CtpSettlementInfoConfirm {
    const char* broker_id;
    const char* investor_id;
    const char* confirm_date;
    const char* confirm_time;
    int32_t settlement_id;
} CtpSettlementInfoConfirm;

typedef struct CtpInstrument {
    const char* instrument_id;
    const char* exchange_id;
    const char* instrument_name;
    const char* product_id;
    char product_class;
    int32_t volume_multiple;
    double price_tick;
    double long_margin_ratio;
    double short_margin_ratio;
    int32_t max_market_order_volume;
    int32_t min_market_order_volume;
    int32_t max_limit_order_volume;
    int32_t min_limit_order_volume;
    int32_t is_trading;
    const char* expire_date;
} CtpInstrument;

typedef struct CtpTradingAccount {
    const char* broker_id;
    const char* account_id;
    const char* trading_day;
    const char* currency_id;
    double pre_balance;
    double deposit;
    double withdraw;
    double frozen_margin;
    double frozen_cash;
    double frozen_commission;
    double curr_margin;
    double commission;
    double close_profit;
    double position_profit;
    double balance;
    double available;
    double withdraw_quota;
    double exchange_margin;
} CtpTradingAccount;

typedef struct CtpInvestorPosition {
    const char* instrument_id;
    const char* exchange_id;
    const char* broker_id;
    const char* investor_id;
    char posi_direction;
    char hedge_flag;
    char position_date;
    int32_t yd_position;
    int32_t position;
    int32_t today_position;
    int32_t long_frozen;
    int32_t short_frozen;
    int32_t open_volume;
    int32_t close_volume;
    double position_cost;
    double open_cost;
    double use_margin;
    double frozen_margin;
    double frozen_commission;
    double commission;
    double close_profit;
    double position_profit;
    double pre_settlement_price;
    double settlement_price;
    const char* trading_day;
} CtpInvestorPosition;

typedef struct CtpInvestorPositionDetail {
    const char* instrument_id;
    const char* exchange_id;
    const char* broker_id;
    const char* investor_id;
    char hedge_flag;
    char direction;
    const char* open_date;
    const char* trade_id;
    int32_t volume;
    double open_price;
    const char* trading_day;
    double close_profit_by_date;
    double close_profit_by_trade;
    double position_profit_by_date;
    double position_profit_by_trade;
    double margin;
    double exch_margin;
    double last_settlement_price;
    double settlement_price;
    int32_t close_volume;
    double close_amount;
} CtpInvestorPositionDetail;

typedef struct CtpOrder {
    const char* broker_id;
    const char* investor_id;
    const char* instrument_id;
    const char* exchange_id;
    const char* order_ref;
    const char* order_sys_id;
    const char* order_local_id;
    char order_price_type;
    char direction;
    char offset_flag;
    char hedge_flag;
    double limit_price;
    int32_t volume_total_original;
    int32_t volume_traded;
    int32_t volume_total;
    char order_status;
    char order_submit_status;
    int32_t front_id;
    int32_t session_id;
    int32_t request_id;
    const char* trading_day;
    const char* insert_date;
    const char* insert_time;
    const char* update_time;
    const char* cancel_time;
    const char* status_msg;
} CtpOrder;

typedef struct CtpTrade {
    const char* broker_id;
    const char* investor_id;
    const char* instrument_id;
    const char* exchange_id;
    const char* order_ref;
    const char* order_sys_id;
    const char* trade_id;
    char direction;
    char offset_flag;
    char hedge_flag;
    double price;
    int32_t volume;
    const char* trading_day;
    const char* trade_date;
    const char* trade_time;
} CtpTrade;

typedef struct CtpInputOrderRsp {
    const char* instrument_id;
    const char* exchange_id;
    const char* order_ref;
    char direction;
    char offset_flag;
    double limit_price;
    int32_t volume_total_original;
    int32_t request_id;
} CtpInputOrderRsp;

typedef struct CtpOrderActionRsp {
    const char* instrument_id;
    const char* exchange_id;
    const char* order_ref;
    const char* order_sys_id;
    int32_t front_id;
    int32_t session_id;
    int32_t request_id;
    const char* status_msg;
} CtpOrderActionRsp;

typedef struct CtpDepthMarketData {
    const char* trading_day;
    const char* action_day;
    const char* instrument_id;
    const char* exchange_id;
    const char* update_time;
    int32_t update_millisec;
    double last_price;
    double pre_settlement_price;
    double pre_close_price;
    double pre_open_interest;
    double open_price;
    double highest_price;
    double lowest_price;
    int32_t volume;
    double turnover;
    double open_interest;
    double close_price;
    double settlement_price;
    double upper_limit_price;
    double lower_limit_price;
    double average_price;
    double bid_prices[5];
    int32_t bid_volumes[5];
    double ask_prices[5];
    int32_t ask_volumes[5];
} CtpDepthMarketData;

/* ---- Request Input Structs ---- */

typedef struct CtpReqAuthenticate {
    const char* broker_id;
    const char* user_id;
    const char* user_product_info;
    const char* auth_code;
    const char* app_id;
} CtpReqAuthenticate;

typedef struct CtpReqUserLogin {
    const char* broker_id;
    const char* user_id;
    const char* password;
    const char* user_product_info;
} CtpReqUserLogin;

typedef struct CtpReqUserPasswordUpdate {
    const char* broker_id;
    const char* user_id;
    const char* old_password;
    const char* new_password;
} CtpReqUserPasswordUpdate;

typedef struct CtpReqOrderInsert {
    const char* broker_id;
    const char* investor_id;
    const char* instrument_id;
    const char* exchange_id;
    const char* order_ref;
    char order_price_type;
    char direction;
    char offset_flag;
    char hedge_flag;
    double limit_price;
    int32_t volume_total_original;
    char time_condition;
    char volume_condition;
    int32_t min_volume;
    char contingent_condition;
    double stop_price;
    char force_close_reason;
    int32_t is_auto_suspend;
    int32_t user_force_close;
    int32_t request_id;
} CtpReqOrderInsert;

typedef struct CtpReqOrderAction {
    const char* broker_id;
    const char* investor_id;
    const char* instrument_id;
    const char* exchange_id;
    const char* order_ref;
    const char* order_sys_id;
    int32_t front_id;
    int32_t session_id;
    char action_flag;
    double limit_price;
    int32_t volume_change;
    const char* user_id;
    int32_t request_id;
} CtpReqOrderAction;

/* ---- Callback Tables ---- */

typedef struct CtpTraderCallbacks {
    void (*on_front_connected)(void* user_data);
    void (*on_front_disconnected)(void* user_data, int32_t reason);
    void (*on_heart_beat_warning)(void* user_data, int32_t time_lapse);
    void (*on_rsp_authenticate)(
        void* user_data,
        const CtpRspAuthenticate* data,
        const CtpRspInfo* rsp_info,
        int32_t request_id,
        bool is_last
    );
    void (*on_rsp_user_login)(
        void* user_data,
        const CtpRspUserLogin* data,
        const CtpRspInfo* rsp_info,
        int32_t request_id,
        bool is_last
    );
    void (*on_rsp_user_password_update)(
        void* user_data,
        const CtpUserPasswordUpdate* data,
        const CtpRspInfo* rsp_info,
        int32_t request_id,
        bool is_last
    );
    void (*on_rsp_qry_settlement_info)(
        void* user_data,
        const CtpSettlementInfo* data,
        const CtpRspInfo* rsp_info,
        int32_t request_id,
        bool is_last
    );
    void (*on_rsp_settlement_info_confirm)(
        void* user_data,
        const CtpSettlementInfoConfirm* data,
        const CtpRspInfo* rsp_info,
        int32_t request_id,
        bool is_last
    );
    void (*on_rsp_qry_instrument)(
        void* user_data,
        const CtpInstrument* data,
        const CtpRspInfo* rsp_info,
        int32_t request_id,
        bool is_last
    );
    void (*on_rsp_qry_trading_account)(
        void* user_data,
        const CtpTradingAccount* data,
        const CtpRspInfo* rsp_info,
        int32_t request_id,
        bool is_last
    );
    void (*on_rsp_qry_investor_position)(
        void* user_data,
        const CtpInvestorPosition* data,
        const CtpRspInfo* rsp_info,
        int32_t request_id,
        bool is_last
    );
    void (*on_rsp_qry_investor_position_detail)(
        void* user_data,
        const CtpInvestorPositionDetail* data,
        const CtpRspInfo* rsp_info,
        int32_t request_id,
        bool is_last
    );
    void (*on_rsp_qry_order)(
        void* user_data,
        const CtpOrder* data,
        const CtpRspInfo* rsp_info,
        int32_t request_id,
        bool is_last
    );
    void (*on_rsp_qry_trade)(
        void* user_data,
        const CtpTrade* data,
        const CtpRspInfo* rsp_info,
        int32_t request_id,
        bool is_last
    );
    void (*on_rsp_order_insert)(
        void* user_data,
        const CtpInputOrderRsp* data,
        const CtpRspInfo* rsp_info,
        int32_t request_id,
        bool is_last
    );
    void (*on_err_rtn_order_insert)(
        void* user_data,
        const CtpInputOrderRsp* data,
        const CtpRspInfo* rsp_info
    );
    void (*on_rsp_order_action)(
        void* user_data,
        const CtpOrderActionRsp* data,
        const CtpRspInfo* rsp_info,
        int32_t request_id,
        bool is_last
    );
    void (*on_err_rtn_order_action)(
        void* user_data,
        const CtpOrderActionRsp* data,
        const CtpRspInfo* rsp_info
    );
    void (*on_rtn_order)(void* user_data, const CtpOrder* data);
    void (*on_rtn_trade)(void* user_data, const CtpTrade* data);
    void (*on_rsp_error)(
        void* user_data,
        const CtpRspInfo* rsp_info,
        int32_t request_id,
        bool is_last
    );
} CtpTraderCallbacks;

typedef struct CtpMdCallbacks {
    void (*on_front_connected)(void* user_data);
    void (*on_front_disconnected)(void* user_data, int32_t reason);
    void (*on_heart_beat_warning)(void* user_data, int32_t time_lapse);
    void (*on_rsp_user_login)(
        void* user_data,
        const CtpRspUserLogin* data,
        const CtpRspInfo* rsp_info,
        int32_t request_id,
        bool is_last
    );
    void (*on_rsp_sub_market_data)(
        void* user_data,
        const char* instrument_id,
        const CtpRspInfo* rsp_info,
        int32_t request_id,
        bool is_last
    );
    void (*on_rsp_unsub_market_data)(
        void* user_data,
        const char* instrument_id,
        const CtpRspInfo* rsp_info,
        int32_t request_id,
        bool is_last
    );
    void (*on_rtn_depth_market_data)(
        void* user_data,
        const CtpDepthMarketData* data
    );
    void (*on_rsp_error)(
        void* user_data,
        const CtpRspInfo* rsp_info,
        int32_t request_id,
        bool is_last
    );
} CtpMdCallbacks;

/* ---- Version Queries ---- */

const char* ctp_trader_api_version(void);
const char* ctp_md_api_version(void);

/* ---- Trader API ---- */

CtpTraderHandle* ctp_trader_create(
    const char* flow_path,
    bool is_production_mode,
    const CtpTraderCallbacks* callbacks,
    void* user_data
);
void ctp_trader_register_front(CtpTraderHandle* handle, const char* front_addr);
void ctp_trader_subscribe_topics(
    CtpTraderHandle* handle,
    int32_t private_resume_type,
    int32_t public_resume_type
);
void ctp_trader_init(CtpTraderHandle* handle);
void ctp_trader_destroy(CtpTraderHandle* handle);

int32_t ctp_trader_req_authenticate(
    CtpTraderHandle* handle,
    const CtpReqAuthenticate* req,
    int32_t request_id
);
int32_t ctp_trader_req_user_login(
    CtpTraderHandle* handle,
    const CtpReqUserLogin* req,
    int32_t request_id
);
int32_t ctp_trader_req_user_password_update(
    CtpTraderHandle* handle,
    const CtpReqUserPasswordUpdate* req,
    int32_t request_id
);
int32_t ctp_trader_req_qry_settlement_info(
    CtpTraderHandle* handle,
    const char* broker_id,
    const char* investor_id,
    const char* trading_day,
    int32_t request_id
);
int32_t ctp_trader_req_settlement_info_confirm(
    CtpTraderHandle* handle,
    const char* broker_id,
    const char* investor_id,
    int32_t request_id
);
int32_t ctp_trader_req_qry_instrument(
    CtpTraderHandle* handle,
    const char* instrument_id,
    const char* exchange_id,
    int32_t request_id
);
int32_t ctp_trader_req_qry_trading_account(
    CtpTraderHandle* handle,
    const char* broker_id,
    const char* investor_id,
    int32_t request_id
);
int32_t ctp_trader_req_qry_investor_position(
    CtpTraderHandle* handle,
    const char* broker_id,
    const char* investor_id,
    const char* instrument_id,
    const char* exchange_id,
    int32_t request_id
);
int32_t ctp_trader_req_qry_investor_position_detail(
    CtpTraderHandle* handle,
    const char* broker_id,
    const char* investor_id,
    const char* instrument_id,
    const char* exchange_id,
    int32_t request_id
);
int32_t ctp_trader_req_qry_order(
    CtpTraderHandle* handle,
    const char* broker_id,
    const char* investor_id,
    const char* instrument_id,
    const char* exchange_id,
    int32_t request_id
);
int32_t ctp_trader_req_qry_trade(
    CtpTraderHandle* handle,
    const char* broker_id,
    const char* investor_id,
    const char* instrument_id,
    const char* exchange_id,
    int32_t request_id
);
int32_t ctp_trader_req_order_insert(
    CtpTraderHandle* handle,
    const CtpReqOrderInsert* req,
    int32_t request_id
);
int32_t ctp_trader_req_order_action(
    CtpTraderHandle* handle,
    const CtpReqOrderAction* req,
    int32_t request_id
);

/* ---- Market Data API ---- */

CtpMdHandle* ctp_md_create(
    const char* flow_path,
    bool is_using_udp,
    bool is_multicast,
    bool is_production_mode,
    const CtpMdCallbacks* callbacks,
    void* user_data
);
void ctp_md_register_front(CtpMdHandle* handle, const char* front_addr);
void ctp_md_init(CtpMdHandle* handle);
void ctp_md_destroy(CtpMdHandle* handle);

int32_t ctp_md_req_user_login(
    CtpMdHandle* handle,
    const CtpReqUserLogin* req,
    int32_t request_id
);
int32_t ctp_md_subscribe_market_data(
    CtpMdHandle* handle,
    const char* const* instruments,
    int32_t count
);
int32_t ctp_md_unsubscribe_market_data(
    CtpMdHandle* handle,
    const char* const* instruments,
    int32_t count
);

#ifdef __cplusplus
}
#endif

#endif /* RAPIER_CTP_SHIM_H */
