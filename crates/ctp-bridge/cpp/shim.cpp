#include "shim.h"

#include <cstring>
#include <string>
#include <vector>

#include "ThostFtdcMdApi.h"
#include "ThostFtdcTraderApi.h"

namespace {

// Safe, MSVC/GCC/Clang-clean fixed-buffer C-string copy that always NUL-terminates.
template <size_t N>
void copy_cstr(char (&dst)[N], const char* src) {
    if (!src) {
        dst[0] = '\0';
        return;
    }
    const size_t len = std::strlen(src);
    const size_t n = (len < N - 1) ? len : (N - 1);
    if (n > 0) {
        std::memcpy(dst, src, n);
    }
    dst[n] = '\0';
}

CtpRspInfo make_rsp_info(const CThostFtdcRspInfoField* p) {
    CtpRspInfo info{};
    if (p) {
        info.error_id = p->ErrorID;
        info.error_msg = p->ErrorMsg;
    } else {
        info.error_id = 0;
        info.error_msg = nullptr;
    }
    return info;
}

CtpRspUserLogin make_rsp_user_login(const CThostFtdcRspUserLoginField* p) {
    CtpRspUserLogin out{};
    out.trading_day = p->TradingDay;
    out.login_time = p->LoginTime;
    out.broker_id = p->BrokerID;
    out.user_id = p->UserID;
    out.system_name = p->SystemName;
    out.front_id = p->FrontID;
    out.session_id = p->SessionID;
    out.max_order_ref = p->MaxOrderRef;
    out.shfe_time = p->SHFETime;
    out.dce_time = p->DCETime;
    out.czce_time = p->CZCETime;
    out.ffex_time = p->FFEXTime;
    out.ine_time = p->INETime;
    out.gfex_time = p->GFEXTime;
    return out;
}

CtpOrder make_order(const CThostFtdcOrderField* p) {
    CtpOrder out{};
    out.broker_id = p->BrokerID;
    out.investor_id = p->InvestorID;
    out.instrument_id = p->InstrumentID;
    out.exchange_id = p->ExchangeID;
    out.order_ref = p->OrderRef;
    out.order_sys_id = p->OrderSysID;
    out.order_local_id = p->OrderLocalID;
    out.order_price_type = p->OrderPriceType;
    out.direction = p->Direction;
    out.offset_flag = p->CombOffsetFlag[0];
    out.hedge_flag = p->CombHedgeFlag[0];
    out.limit_price = p->LimitPrice;
    out.volume_total_original = p->VolumeTotalOriginal;
    out.volume_traded = p->VolumeTraded;
    out.volume_total = p->VolumeTotal;
    out.order_status = p->OrderStatus;
    out.order_submit_status = p->OrderSubmitStatus;
    out.front_id = p->FrontID;
    out.session_id = p->SessionID;
    out.request_id = p->RequestID;
    out.trading_day = p->TradingDay;
    out.insert_date = p->InsertDate;
    out.insert_time = p->InsertTime;
    out.update_time = p->UpdateTime;
    out.cancel_time = p->CancelTime;
    out.status_msg = p->StatusMsg;
    return out;
}

CtpTrade make_trade(const CThostFtdcTradeField* p) {
    CtpTrade out{};
    out.broker_id = p->BrokerID;
    out.investor_id = p->InvestorID;
    out.instrument_id = p->InstrumentID;
    out.exchange_id = p->ExchangeID;
    out.order_ref = p->OrderRef;
    out.order_sys_id = p->OrderSysID;
    out.trade_id = p->TradeID;
    out.direction = p->Direction;
    out.offset_flag = p->OffsetFlag;
    out.hedge_flag = p->HedgeFlag;
    out.price = p->Price;
    out.volume = p->Volume;
    out.trading_day = p->TradingDay;
    out.trade_date = p->TradeDate;
    out.trade_time = p->TradeTime;
    return out;
}

CtpInputOrderRsp make_input_order_rsp(const CThostFtdcInputOrderField* p) {
    CtpInputOrderRsp out{};
    out.instrument_id = p->InstrumentID;
    out.exchange_id = p->ExchangeID;
    out.order_ref = p->OrderRef;
    out.direction = p->Direction;
    out.offset_flag = p->CombOffsetFlag[0];
    out.limit_price = p->LimitPrice;
    out.volume_total_original = p->VolumeTotalOriginal;
    out.request_id = p->RequestID;
    return out;
}

THOST_TE_RESUME_TYPE to_resume_type(int32_t v) {
    switch (v) {
        case 0:
            return THOST_TERT_RESTART;
        case 1:
            return THOST_TERT_RESUME;
        case 2:
            return THOST_TERT_QUICK;
        case 3:
            return THOST_TERT_NONE;
        default:
            return THOST_TERT_QUICK;
    }
}

class TraderSpiBridge final : public CThostFtdcTraderSpi {
public:
    TraderSpiBridge(CtpTraderCallbacks cbs, void* user_data)
        : cbs_(cbs), user_data_(user_data) {}

    void OnFrontConnected() override {
        if (cbs_.on_front_connected) {
            cbs_.on_front_connected(user_data_);
        }
    }

    void OnFrontDisconnected(int nReason) override {
        if (cbs_.on_front_disconnected) {
            cbs_.on_front_disconnected(user_data_, static_cast<int32_t>(nReason));
        }
    }

    void OnHeartBeatWarning(int nTimeLapse) override {
        if (cbs_.on_heart_beat_warning) {
            cbs_.on_heart_beat_warning(user_data_, static_cast<int32_t>(nTimeLapse));
        }
    }

    void OnRspAuthenticate(
        CThostFtdcRspAuthenticateField* pRspAuthenticateField,
        CThostFtdcRspInfoField* pRspInfo,
        int nRequestID,
        bool bIsLast
    ) override {
        if (!cbs_.on_rsp_authenticate) {
            return;
        }
        CtpRspAuthenticate data{};
        const CtpRspAuthenticate* data_ptr = nullptr;
        if (pRspAuthenticateField) {
            data.broker_id = pRspAuthenticateField->BrokerID;
            data.user_id = pRspAuthenticateField->UserID;
            data.app_id = pRspAuthenticateField->AppID;
            data.app_type = pRspAuthenticateField->AppType;
            data_ptr = &data;
        }
        const CtpRspInfo info = make_rsp_info(pRspInfo);
        cbs_.on_rsp_authenticate(
            user_data_,
            data_ptr,
            pRspInfo ? &info : nullptr,
            static_cast<int32_t>(nRequestID),
            bIsLast
        );
    }

    void OnRspUserLogin(
        CThostFtdcRspUserLoginField* pRspUserLogin,
        CThostFtdcRspInfoField* pRspInfo,
        int nRequestID,
        bool bIsLast
    ) override {
        if (!cbs_.on_rsp_user_login) {
            return;
        }
        CtpRspUserLogin data{};
        const CtpRspUserLogin* data_ptr = nullptr;
        if (pRspUserLogin) {
            data = make_rsp_user_login(pRspUserLogin);
            data_ptr = &data;
        }
        const CtpRspInfo info = make_rsp_info(pRspInfo);
        cbs_.on_rsp_user_login(
            user_data_,
            data_ptr,
            pRspInfo ? &info : nullptr,
            static_cast<int32_t>(nRequestID),
            bIsLast
        );
    }

    void OnRspUserPasswordUpdate(
        CThostFtdcUserPasswordUpdateField* pUserPasswordUpdate,
        CThostFtdcRspInfoField* pRspInfo,
        int nRequestID,
        bool bIsLast
    ) override {
        if (!cbs_.on_rsp_user_password_update) {
            return;
        }
        CtpUserPasswordUpdate data{};
        const CtpUserPasswordUpdate* data_ptr = nullptr;
        if (pUserPasswordUpdate) {
            data.broker_id = pUserPasswordUpdate->BrokerID;
            data.user_id = pUserPasswordUpdate->UserID;
            data_ptr = &data;
        }
        const CtpRspInfo info = make_rsp_info(pRspInfo);
        cbs_.on_rsp_user_password_update(
            user_data_,
            data_ptr,
            pRspInfo ? &info : nullptr,
            static_cast<int32_t>(nRequestID),
            bIsLast
        );
    }

    void OnRspQrySettlementInfo(
        CThostFtdcSettlementInfoField* pSettlementInfo,
        CThostFtdcRspInfoField* pRspInfo,
        int nRequestID,
        bool bIsLast
    ) override {
        if (!cbs_.on_rsp_qry_settlement_info) {
            return;
        }
        CtpSettlementInfo data{};
        const CtpSettlementInfo* data_ptr = nullptr;
        if (pSettlementInfo) {
            data.trading_day = pSettlementInfo->TradingDay;
            data.settlement_id = pSettlementInfo->SettlementID;
            data.broker_id = pSettlementInfo->BrokerID;
            data.investor_id = pSettlementInfo->InvestorID;
            data.sequence_no = pSettlementInfo->SequenceNo;
            data.content = pSettlementInfo->Content;
            data_ptr = &data;
        }
        const CtpRspInfo info = make_rsp_info(pRspInfo);
        cbs_.on_rsp_qry_settlement_info(
            user_data_,
            data_ptr,
            pRspInfo ? &info : nullptr,
            static_cast<int32_t>(nRequestID),
            bIsLast
        );
    }

    void OnRspSettlementInfoConfirm(
        CThostFtdcSettlementInfoConfirmField* pSettlementInfoConfirm,
        CThostFtdcRspInfoField* pRspInfo,
        int nRequestID,
        bool bIsLast
    ) override {
        if (!cbs_.on_rsp_settlement_info_confirm) {
            return;
        }
        CtpSettlementInfoConfirm data{};
        const CtpSettlementInfoConfirm* data_ptr = nullptr;
        if (pSettlementInfoConfirm) {
            data.broker_id = pSettlementInfoConfirm->BrokerID;
            data.investor_id = pSettlementInfoConfirm->InvestorID;
            data.confirm_date = pSettlementInfoConfirm->ConfirmDate;
            data.confirm_time = pSettlementInfoConfirm->ConfirmTime;
            data.settlement_id = pSettlementInfoConfirm->SettlementID;
            data_ptr = &data;
        }
        const CtpRspInfo info = make_rsp_info(pRspInfo);
        cbs_.on_rsp_settlement_info_confirm(
            user_data_,
            data_ptr,
            pRspInfo ? &info : nullptr,
            static_cast<int32_t>(nRequestID),
            bIsLast
        );
    }

    void OnRspQryInstrument(
        CThostFtdcInstrumentField* pInstrument,
        CThostFtdcRspInfoField* pRspInfo,
        int nRequestID,
        bool bIsLast
    ) override {
        if (!cbs_.on_rsp_qry_instrument) {
            return;
        }
        CtpInstrument data{};
        const CtpInstrument* data_ptr = nullptr;
        if (pInstrument) {
            data.instrument_id = pInstrument->InstrumentID;
            data.exchange_id = pInstrument->ExchangeID;
            data.instrument_name = pInstrument->InstrumentName;
            data.product_id = pInstrument->ProductID;
            data.product_class = pInstrument->ProductClass;
            data.volume_multiple = pInstrument->VolumeMultiple;
            data.price_tick = pInstrument->PriceTick;
            data.long_margin_ratio = pInstrument->LongMarginRatio;
            data.short_margin_ratio = pInstrument->ShortMarginRatio;
            data.max_market_order_volume = pInstrument->MaxMarketOrderVolume;
            data.min_market_order_volume = pInstrument->MinMarketOrderVolume;
            data.max_limit_order_volume = pInstrument->MaxLimitOrderVolume;
            data.min_limit_order_volume = pInstrument->MinLimitOrderVolume;
            data.is_trading = pInstrument->IsTrading;
            data.expire_date = pInstrument->ExpireDate;
            data_ptr = &data;
        }
        const CtpRspInfo info = make_rsp_info(pRspInfo);
        cbs_.on_rsp_qry_instrument(
            user_data_,
            data_ptr,
            pRspInfo ? &info : nullptr,
            static_cast<int32_t>(nRequestID),
            bIsLast
        );
    }

    void OnRspQryTradingAccount(
        CThostFtdcTradingAccountField* pTradingAccount,
        CThostFtdcRspInfoField* pRspInfo,
        int nRequestID,
        bool bIsLast
    ) override {
        if (!cbs_.on_rsp_qry_trading_account) {
            return;
        }
        CtpTradingAccount data{};
        const CtpTradingAccount* data_ptr = nullptr;
        if (pTradingAccount) {
            data.broker_id = pTradingAccount->BrokerID;
            data.account_id = pTradingAccount->AccountID;
            data.trading_day = pTradingAccount->TradingDay;
            data.currency_id = pTradingAccount->CurrencyID;
            data.pre_balance = pTradingAccount->PreBalance;
            data.deposit = pTradingAccount->Deposit;
            data.withdraw = pTradingAccount->Withdraw;
            data.frozen_margin = pTradingAccount->FrozenMargin;
            data.frozen_cash = pTradingAccount->FrozenCash;
            data.frozen_commission = pTradingAccount->FrozenCommission;
            data.curr_margin = pTradingAccount->CurrMargin;
            data.commission = pTradingAccount->Commission;
            data.close_profit = pTradingAccount->CloseProfit;
            data.position_profit = pTradingAccount->PositionProfit;
            data.balance = pTradingAccount->Balance;
            data.available = pTradingAccount->Available;
            data.withdraw_quota = pTradingAccount->WithdrawQuota;
            data.exchange_margin = pTradingAccount->ExchangeMargin;
            data_ptr = &data;
        }
        const CtpRspInfo info = make_rsp_info(pRspInfo);
        cbs_.on_rsp_qry_trading_account(
            user_data_,
            data_ptr,
            pRspInfo ? &info : nullptr,
            static_cast<int32_t>(nRequestID),
            bIsLast
        );
    }

    void OnRspQryInvestorPosition(
        CThostFtdcInvestorPositionField* pInvestorPosition,
        CThostFtdcRspInfoField* pRspInfo,
        int nRequestID,
        bool bIsLast
    ) override {
        if (!cbs_.on_rsp_qry_investor_position) {
            return;
        }
        CtpInvestorPosition data{};
        const CtpInvestorPosition* data_ptr = nullptr;
        if (pInvestorPosition) {
            data.instrument_id = pInvestorPosition->InstrumentID;
            data.exchange_id = pInvestorPosition->ExchangeID;
            data.broker_id = pInvestorPosition->BrokerID;
            data.investor_id = pInvestorPosition->InvestorID;
            data.posi_direction = pInvestorPosition->PosiDirection;
            data.hedge_flag = pInvestorPosition->HedgeFlag;
            data.position_date = pInvestorPosition->PositionDate;
            data.yd_position = pInvestorPosition->YdPosition;
            data.position = pInvestorPosition->Position;
            data.today_position = pInvestorPosition->TodayPosition;
            data.long_frozen = pInvestorPosition->LongFrozen;
            data.short_frozen = pInvestorPosition->ShortFrozen;
            data.open_volume = pInvestorPosition->OpenVolume;
            data.close_volume = pInvestorPosition->CloseVolume;
            data.position_cost = pInvestorPosition->PositionCost;
            data.open_cost = pInvestorPosition->OpenCost;
            data.use_margin = pInvestorPosition->UseMargin;
            data.frozen_margin = pInvestorPosition->FrozenMargin;
            data.frozen_commission = pInvestorPosition->FrozenCommission;
            data.commission = pInvestorPosition->Commission;
            data.close_profit = pInvestorPosition->CloseProfit;
            data.position_profit = pInvestorPosition->PositionProfit;
            data.pre_settlement_price = pInvestorPosition->PreSettlementPrice;
            data.settlement_price = pInvestorPosition->SettlementPrice;
            data.trading_day = pInvestorPosition->TradingDay;
            data_ptr = &data;
        }
        const CtpRspInfo info = make_rsp_info(pRspInfo);
        cbs_.on_rsp_qry_investor_position(
            user_data_,
            data_ptr,
            pRspInfo ? &info : nullptr,
            static_cast<int32_t>(nRequestID),
            bIsLast
        );
    }

    void OnRspQryInvestorPositionDetail(
        CThostFtdcInvestorPositionDetailField* pInvestorPositionDetail,
        CThostFtdcRspInfoField* pRspInfo,
        int nRequestID,
        bool bIsLast
    ) override {
        if (!cbs_.on_rsp_qry_investor_position_detail) {
            return;
        }
        CtpInvestorPositionDetail data{};
        const CtpInvestorPositionDetail* data_ptr = nullptr;
        if (pInvestorPositionDetail) {
            data.instrument_id = pInvestorPositionDetail->InstrumentID;
            data.exchange_id = pInvestorPositionDetail->ExchangeID;
            data.broker_id = pInvestorPositionDetail->BrokerID;
            data.investor_id = pInvestorPositionDetail->InvestorID;
            data.hedge_flag = pInvestorPositionDetail->HedgeFlag;
            data.direction = pInvestorPositionDetail->Direction;
            data.open_date = pInvestorPositionDetail->OpenDate;
            data.trade_id = pInvestorPositionDetail->TradeID;
            data.volume = pInvestorPositionDetail->Volume;
            data.open_price = pInvestorPositionDetail->OpenPrice;
            data.trading_day = pInvestorPositionDetail->TradingDay;
            data.close_profit_by_date = pInvestorPositionDetail->CloseProfitByDate;
            data.close_profit_by_trade = pInvestorPositionDetail->CloseProfitByTrade;
            data.position_profit_by_date = pInvestorPositionDetail->PositionProfitByDate;
            data.position_profit_by_trade = pInvestorPositionDetail->PositionProfitByTrade;
            data.margin = pInvestorPositionDetail->Margin;
            data.exch_margin = pInvestorPositionDetail->ExchMargin;
            data.last_settlement_price = pInvestorPositionDetail->LastSettlementPrice;
            data.settlement_price = pInvestorPositionDetail->SettlementPrice;
            data.close_volume = pInvestorPositionDetail->CloseVolume;
            data.close_amount = pInvestorPositionDetail->CloseAmount;
            data_ptr = &data;
        }
        const CtpRspInfo info = make_rsp_info(pRspInfo);
        cbs_.on_rsp_qry_investor_position_detail(
            user_data_,
            data_ptr,
            pRspInfo ? &info : nullptr,
            static_cast<int32_t>(nRequestID),
            bIsLast
        );
    }

    void OnRspQryOrder(
        CThostFtdcOrderField* pOrder,
        CThostFtdcRspInfoField* pRspInfo,
        int nRequestID,
        bool bIsLast
    ) override {
        if (!cbs_.on_rsp_qry_order) {
            return;
        }
        CtpOrder data{};
        const CtpOrder* data_ptr = nullptr;
        if (pOrder) {
            data = make_order(pOrder);
            data_ptr = &data;
        }
        const CtpRspInfo info = make_rsp_info(pRspInfo);
        cbs_.on_rsp_qry_order(
            user_data_,
            data_ptr,
            pRspInfo ? &info : nullptr,
            static_cast<int32_t>(nRequestID),
            bIsLast
        );
    }

    void OnRspQryTrade(
        CThostFtdcTradeField* pTrade,
        CThostFtdcRspInfoField* pRspInfo,
        int nRequestID,
        bool bIsLast
    ) override {
        if (!cbs_.on_rsp_qry_trade) {
            return;
        }
        CtpTrade data{};
        const CtpTrade* data_ptr = nullptr;
        if (pTrade) {
            data = make_trade(pTrade);
            data_ptr = &data;
        }
        const CtpRspInfo info = make_rsp_info(pRspInfo);
        cbs_.on_rsp_qry_trade(
            user_data_,
            data_ptr,
            pRspInfo ? &info : nullptr,
            static_cast<int32_t>(nRequestID),
            bIsLast
        );
    }

    void OnRspOrderInsert(
        CThostFtdcInputOrderField* pInputOrder,
        CThostFtdcRspInfoField* pRspInfo,
        int nRequestID,
        bool bIsLast
    ) override {
        if (!cbs_.on_rsp_order_insert) {
            return;
        }
        CtpInputOrderRsp data{};
        const CtpInputOrderRsp* data_ptr = nullptr;
        if (pInputOrder) {
            data = make_input_order_rsp(pInputOrder);
            data_ptr = &data;
        }
        const CtpRspInfo info = make_rsp_info(pRspInfo);
        cbs_.on_rsp_order_insert(
            user_data_,
            data_ptr,
            pRspInfo ? &info : nullptr,
            static_cast<int32_t>(nRequestID),
            bIsLast
        );
    }

    void OnErrRtnOrderInsert(
        CThostFtdcInputOrderField* pInputOrder,
        CThostFtdcRspInfoField* pRspInfo
    ) override {
        if (!cbs_.on_err_rtn_order_insert) {
            return;
        }
        CtpInputOrderRsp data{};
        const CtpInputOrderRsp* data_ptr = nullptr;
        if (pInputOrder) {
            data = make_input_order_rsp(pInputOrder);
            data_ptr = &data;
        }
        const CtpRspInfo info = make_rsp_info(pRspInfo);
        cbs_.on_err_rtn_order_insert(user_data_, data_ptr, pRspInfo ? &info : nullptr);
    }

    void OnRspOrderAction(
        CThostFtdcInputOrderActionField* pInputOrderAction,
        CThostFtdcRspInfoField* pRspInfo,
        int nRequestID,
        bool bIsLast
    ) override {
        if (!cbs_.on_rsp_order_action) {
            return;
        }
        CtpOrderActionRsp data{};
        const CtpOrderActionRsp* data_ptr = nullptr;
        if (pInputOrderAction) {
            data.instrument_id = pInputOrderAction->InstrumentID;
            data.exchange_id = pInputOrderAction->ExchangeID;
            data.order_ref = pInputOrderAction->OrderRef;
            data.order_sys_id = pInputOrderAction->OrderSysID;
            data.front_id = pInputOrderAction->FrontID;
            data.session_id = pInputOrderAction->SessionID;
            data.request_id = pInputOrderAction->RequestID;
            data.status_msg = nullptr;
            data_ptr = &data;
        }
        const CtpRspInfo info = make_rsp_info(pRspInfo);
        cbs_.on_rsp_order_action(
            user_data_,
            data_ptr,
            pRspInfo ? &info : nullptr,
            static_cast<int32_t>(nRequestID),
            bIsLast
        );
    }

    void OnErrRtnOrderAction(
        CThostFtdcOrderActionField* pOrderAction,
        CThostFtdcRspInfoField* pRspInfo
    ) override {
        if (!cbs_.on_err_rtn_order_action) {
            return;
        }
        CtpOrderActionRsp data{};
        const CtpOrderActionRsp* data_ptr = nullptr;
        if (pOrderAction) {
            data.instrument_id = pOrderAction->InstrumentID;
            data.exchange_id = pOrderAction->ExchangeID;
            data.order_ref = pOrderAction->OrderRef;
            data.order_sys_id = pOrderAction->OrderSysID;
            data.front_id = pOrderAction->FrontID;
            data.session_id = pOrderAction->SessionID;
            data.request_id = pOrderAction->RequestID;
            data.status_msg = pOrderAction->StatusMsg;
            data_ptr = &data;
        }
        const CtpRspInfo info = make_rsp_info(pRspInfo);
        cbs_.on_err_rtn_order_action(user_data_, data_ptr, pRspInfo ? &info : nullptr);
    }

    void OnRtnOrder(CThostFtdcOrderField* pOrder) override {
        if (!cbs_.on_rtn_order || !pOrder) {
            return;
        }
        const CtpOrder data = make_order(pOrder);
        cbs_.on_rtn_order(user_data_, &data);
    }

    void OnRtnTrade(CThostFtdcTradeField* pTrade) override {
        if (!cbs_.on_rtn_trade || !pTrade) {
            return;
        }
        const CtpTrade data = make_trade(pTrade);
        cbs_.on_rtn_trade(user_data_, &data);
    }

    void OnRspError(
        CThostFtdcRspInfoField* pRspInfo,
        int nRequestID,
        bool bIsLast
    ) override {
        if (!cbs_.on_rsp_error) {
            return;
        }
        const CtpRspInfo info = make_rsp_info(pRspInfo);
        cbs_.on_rsp_error(
            user_data_,
            pRspInfo ? &info : nullptr,
            static_cast<int32_t>(nRequestID),
            bIsLast
        );
    }

private:
    CtpTraderCallbacks cbs_;
    void* user_data_;
};

class MdSpiBridge final : public CThostFtdcMdSpi {
public:
    MdSpiBridge(CtpMdCallbacks cbs, void* user_data)
        : cbs_(cbs), user_data_(user_data) {}

    void OnFrontConnected() override {
        if (cbs_.on_front_connected) {
            cbs_.on_front_connected(user_data_);
        }
    }

    void OnFrontDisconnected(int nReason) override {
        if (cbs_.on_front_disconnected) {
            cbs_.on_front_disconnected(user_data_, static_cast<int32_t>(nReason));
        }
    }

    void OnHeartBeatWarning(int nTimeLapse) override {
        if (cbs_.on_heart_beat_warning) {
            cbs_.on_heart_beat_warning(user_data_, static_cast<int32_t>(nTimeLapse));
        }
    }

    void OnRspUserLogin(
        CThostFtdcRspUserLoginField* pRspUserLogin,
        CThostFtdcRspInfoField* pRspInfo,
        int nRequestID,
        bool bIsLast
    ) override {
        if (!cbs_.on_rsp_user_login) {
            return;
        }
        CtpRspUserLogin data{};
        const CtpRspUserLogin* data_ptr = nullptr;
        if (pRspUserLogin) {
            data = make_rsp_user_login(pRspUserLogin);
            data_ptr = &data;
        }
        const CtpRspInfo info = make_rsp_info(pRspInfo);
        cbs_.on_rsp_user_login(
            user_data_,
            data_ptr,
            pRspInfo ? &info : nullptr,
            static_cast<int32_t>(nRequestID),
            bIsLast
        );
    }

    void OnRspSubMarketData(
        CThostFtdcSpecificInstrumentField* pSpecificInstrument,
        CThostFtdcRspInfoField* pRspInfo,
        int nRequestID,
        bool bIsLast
    ) override {
        if (!cbs_.on_rsp_sub_market_data) {
            return;
        }
        const char* inst = pSpecificInstrument ? pSpecificInstrument->InstrumentID : nullptr;
        const CtpRspInfo info = make_rsp_info(pRspInfo);
        cbs_.on_rsp_sub_market_data(
            user_data_,
            inst,
            pRspInfo ? &info : nullptr,
            static_cast<int32_t>(nRequestID),
            bIsLast
        );
    }

    void OnRspUnSubMarketData(
        CThostFtdcSpecificInstrumentField* pSpecificInstrument,
        CThostFtdcRspInfoField* pRspInfo,
        int nRequestID,
        bool bIsLast
    ) override {
        if (!cbs_.on_rsp_unsub_market_data) {
            return;
        }
        const char* inst = pSpecificInstrument ? pSpecificInstrument->InstrumentID : nullptr;
        const CtpRspInfo info = make_rsp_info(pRspInfo);
        cbs_.on_rsp_unsub_market_data(
            user_data_,
            inst,
            pRspInfo ? &info : nullptr,
            static_cast<int32_t>(nRequestID),
            bIsLast
        );
    }

    void OnRtnDepthMarketData(CThostFtdcDepthMarketDataField* p) override {
        if (!cbs_.on_rtn_depth_market_data || !p) {
            return;
        }
        CtpDepthMarketData out{};
        out.trading_day = p->TradingDay;
        out.action_day = p->ActionDay;
        out.instrument_id = p->InstrumentID;
        out.exchange_id = p->ExchangeID;
        out.update_time = p->UpdateTime;
        out.update_millisec = p->UpdateMillisec;
        out.last_price = p->LastPrice;
        out.pre_settlement_price = p->PreSettlementPrice;
        out.pre_close_price = p->PreClosePrice;
        out.pre_open_interest = p->PreOpenInterest;
        out.open_price = p->OpenPrice;
        out.highest_price = p->HighestPrice;
        out.lowest_price = p->LowestPrice;
        out.volume = p->Volume;
        out.turnover = p->Turnover;
        out.open_interest = p->OpenInterest;
        out.close_price = p->ClosePrice;
        out.settlement_price = p->SettlementPrice;
        out.upper_limit_price = p->UpperLimitPrice;
        out.lower_limit_price = p->LowerLimitPrice;
        out.average_price = p->AveragePrice;

        out.bid_prices[0] = p->BidPrice1;
        out.bid_prices[1] = p->BidPrice2;
        out.bid_prices[2] = p->BidPrice3;
        out.bid_prices[3] = p->BidPrice4;
        out.bid_prices[4] = p->BidPrice5;

        out.bid_volumes[0] = p->BidVolume1;
        out.bid_volumes[1] = p->BidVolume2;
        out.bid_volumes[2] = p->BidVolume3;
        out.bid_volumes[3] = p->BidVolume4;
        out.bid_volumes[4] = p->BidVolume5;

        out.ask_prices[0] = p->AskPrice1;
        out.ask_prices[1] = p->AskPrice2;
        out.ask_prices[2] = p->AskPrice3;
        out.ask_prices[3] = p->AskPrice4;
        out.ask_prices[4] = p->AskPrice5;

        out.ask_volumes[0] = p->AskVolume1;
        out.ask_volumes[1] = p->AskVolume2;
        out.ask_volumes[2] = p->AskVolume3;
        out.ask_volumes[3] = p->AskVolume4;
        out.ask_volumes[4] = p->AskVolume5;

        cbs_.on_rtn_depth_market_data(user_data_, &out);
    }

    void OnRspError(
        CThostFtdcRspInfoField* pRspInfo,
        int nRequestID,
        bool bIsLast
    ) override {
        if (!cbs_.on_rsp_error) {
            return;
        }
        const CtpRspInfo info = make_rsp_info(pRspInfo);
        cbs_.on_rsp_error(
            user_data_,
            pRspInfo ? &info : nullptr,
            static_cast<int32_t>(nRequestID),
            bIsLast
        );
    }

private:
    CtpMdCallbacks cbs_;
    void* user_data_;
};

} // namespace

struct CtpTraderHandle {
    CThostFtdcTraderApi* api;
    TraderSpiBridge* spi;
};

struct CtpMdHandle {
    CThostFtdcMdApi* api;
    MdSpiBridge* spi;
};

extern "C" {

const char* ctp_trader_api_version(void) {
    return CThostFtdcTraderApi::GetApiVersion();
}

const char* ctp_md_api_version(void) {
    return CThostFtdcMdApi::GetApiVersion();
}

/* ---- Trader API ---- */

CtpTraderHandle* ctp_trader_create(
    const char* flow_path,
    bool is_production_mode,
    const CtpTraderCallbacks* callbacks,
    void* user_data
) {
    CThostFtdcTraderApi* api =
        CThostFtdcTraderApi::CreateFtdcTraderApi(flow_path ? flow_path : "", is_production_mode);
    if (!api) {
        return nullptr;
    }
    CtpTraderCallbacks cbs{};
    if (callbacks) {
        cbs = *callbacks;
    }
    auto* spi = new TraderSpiBridge(cbs, user_data);
    api->RegisterSpi(spi);
    return new CtpTraderHandle{api, spi};
}

void ctp_trader_register_front(CtpTraderHandle* handle, const char* front_addr) {
    if (!handle || !handle->api || !front_addr) {
        return;
    }
    std::string buf(front_addr);
    handle->api->RegisterFront(buf.data());
}

void ctp_trader_subscribe_topics(
    CtpTraderHandle* handle,
    int32_t private_resume_type,
    int32_t public_resume_type
) {
    if (!handle || !handle->api) {
        return;
    }
    handle->api->SubscribePrivateTopic(to_resume_type(private_resume_type));
    handle->api->SubscribePublicTopic(to_resume_type(public_resume_type));
}

void ctp_trader_init(CtpTraderHandle* handle) {
    if (!handle || !handle->api) {
        return;
    }
    handle->api->Init();
}

void ctp_trader_destroy(CtpTraderHandle* handle) {
    if (!handle) {
        return;
    }
    if (handle->api) {
        handle->api->RegisterSpi(nullptr);
        handle->api->Release();
        handle->api = nullptr;
    }
    delete handle->spi;
    handle->spi = nullptr;
    delete handle;
}

int32_t ctp_trader_req_authenticate(
    CtpTraderHandle* handle,
    const CtpReqAuthenticate* req,
    int32_t request_id
) {
    if (!handle || !handle->api || !req) {
        return -1;
    }
    CThostFtdcReqAuthenticateField field{};
    copy_cstr(field.BrokerID, req->broker_id);
    copy_cstr(field.UserID, req->user_id);
    copy_cstr(field.UserProductInfo, req->user_product_info);
    copy_cstr(field.AuthCode, req->auth_code);
    copy_cstr(field.AppID, req->app_id);
    return handle->api->ReqAuthenticate(&field, request_id);
}

int32_t ctp_trader_req_user_login(
    CtpTraderHandle* handle,
    const CtpReqUserLogin* req,
    int32_t request_id
) {
    if (!handle || !handle->api || !req) {
        return -1;
    }
    CThostFtdcReqUserLoginField field{};
    copy_cstr(field.BrokerID, req->broker_id);
    copy_cstr(field.UserID, req->user_id);
    copy_cstr(field.Password, req->password);
    copy_cstr(field.UserProductInfo, req->user_product_info);
    return handle->api->ReqUserLogin(&field, request_id);
}

int32_t ctp_trader_req_user_password_update(
    CtpTraderHandle* handle,
    const CtpReqUserPasswordUpdate* req,
    int32_t request_id
) {
    if (!handle || !handle->api || !req) {
        return -1;
    }
    CThostFtdcUserPasswordUpdateField field{};
    copy_cstr(field.BrokerID, req->broker_id);
    copy_cstr(field.UserID, req->user_id);
    copy_cstr(field.OldPassword, req->old_password);
    copy_cstr(field.NewPassword, req->new_password);
    return handle->api->ReqUserPasswordUpdate(&field, request_id);
}

int32_t ctp_trader_req_qry_settlement_info(
    CtpTraderHandle* handle,
    const char* broker_id,
    const char* investor_id,
    const char* trading_day,
    int32_t request_id
) {
    if (!handle || !handle->api) {
        return -1;
    }
    CThostFtdcQrySettlementInfoField field{};
    copy_cstr(field.BrokerID, broker_id);
    copy_cstr(field.InvestorID, investor_id);
    copy_cstr(field.TradingDay, trading_day);
    return handle->api->ReqQrySettlementInfo(&field, request_id);
}

int32_t ctp_trader_req_settlement_info_confirm(
    CtpTraderHandle* handle,
    const char* broker_id,
    const char* investor_id,
    int32_t request_id
) {
    if (!handle || !handle->api) {
        return -1;
    }
    CThostFtdcSettlementInfoConfirmField field{};
    copy_cstr(field.BrokerID, broker_id);
    copy_cstr(field.InvestorID, investor_id);
    return handle->api->ReqSettlementInfoConfirm(&field, request_id);
}

int32_t ctp_trader_req_qry_instrument(
    CtpTraderHandle* handle,
    const char* instrument_id,
    const char* exchange_id,
    int32_t request_id
) {
    if (!handle || !handle->api) {
        return -1;
    }
    CThostFtdcQryInstrumentField field{};
    copy_cstr(field.InstrumentID, instrument_id);
    copy_cstr(field.ExchangeID, exchange_id);
    return handle->api->ReqQryInstrument(&field, request_id);
}

int32_t ctp_trader_req_qry_trading_account(
    CtpTraderHandle* handle,
    const char* broker_id,
    const char* investor_id,
    int32_t request_id
) {
    if (!handle || !handle->api) {
        return -1;
    }
    CThostFtdcQryTradingAccountField field{};
    copy_cstr(field.BrokerID, broker_id);
    copy_cstr(field.InvestorID, investor_id);
    return handle->api->ReqQryTradingAccount(&field, request_id);
}

int32_t ctp_trader_req_qry_investor_position(
    CtpTraderHandle* handle,
    const char* broker_id,
    const char* investor_id,
    const char* instrument_id,
    const char* exchange_id,
    int32_t request_id
) {
    if (!handle || !handle->api) {
        return -1;
    }
    CThostFtdcQryInvestorPositionField field{};
    copy_cstr(field.BrokerID, broker_id);
    copy_cstr(field.InvestorID, investor_id);
    copy_cstr(field.InstrumentID, instrument_id);
    copy_cstr(field.ExchangeID, exchange_id);
    return handle->api->ReqQryInvestorPosition(&field, request_id);
}

int32_t ctp_trader_req_qry_investor_position_detail(
    CtpTraderHandle* handle,
    const char* broker_id,
    const char* investor_id,
    const char* instrument_id,
    const char* exchange_id,
    int32_t request_id
) {
    if (!handle || !handle->api) {
        return -1;
    }
    CThostFtdcQryInvestorPositionDetailField field{};
    copy_cstr(field.BrokerID, broker_id);
    copy_cstr(field.InvestorID, investor_id);
    copy_cstr(field.InstrumentID, instrument_id);
    copy_cstr(field.ExchangeID, exchange_id);
    return handle->api->ReqQryInvestorPositionDetail(&field, request_id);
}

int32_t ctp_trader_req_qry_order(
    CtpTraderHandle* handle,
    const char* broker_id,
    const char* investor_id,
    const char* instrument_id,
    const char* exchange_id,
    int32_t request_id
) {
    if (!handle || !handle->api) {
        return -1;
    }
    CThostFtdcQryOrderField field{};
    copy_cstr(field.BrokerID, broker_id);
    copy_cstr(field.InvestorID, investor_id);
    copy_cstr(field.InstrumentID, instrument_id);
    copy_cstr(field.ExchangeID, exchange_id);
    return handle->api->ReqQryOrder(&field, request_id);
}

int32_t ctp_trader_req_qry_trade(
    CtpTraderHandle* handle,
    const char* broker_id,
    const char* investor_id,
    const char* instrument_id,
    const char* exchange_id,
    int32_t request_id
) {
    if (!handle || !handle->api) {
        return -1;
    }
    CThostFtdcQryTradeField field{};
    copy_cstr(field.BrokerID, broker_id);
    copy_cstr(field.InvestorID, investor_id);
    copy_cstr(field.InstrumentID, instrument_id);
    copy_cstr(field.ExchangeID, exchange_id);
    return handle->api->ReqQryTrade(&field, request_id);
}

int32_t ctp_trader_req_order_insert(
    CtpTraderHandle* handle,
    const CtpReqOrderInsert* req,
    int32_t request_id
) {
    if (!handle || !handle->api || !req) {
        return -1;
    }
    CThostFtdcInputOrderField field{};
    copy_cstr(field.BrokerID, req->broker_id);
    copy_cstr(field.InvestorID, req->investor_id);
    copy_cstr(field.InstrumentID, req->instrument_id);
    copy_cstr(field.ExchangeID, req->exchange_id);
    copy_cstr(field.OrderRef, req->order_ref);
    field.OrderPriceType = req->order_price_type;
    field.Direction = req->direction;
    field.CombOffsetFlag[0] = req->offset_flag;
    field.CombHedgeFlag[0] = req->hedge_flag;
    field.LimitPrice = req->limit_price;
    field.VolumeTotalOriginal = req->volume_total_original;
    field.TimeCondition = req->time_condition;
    field.VolumeCondition = req->volume_condition;
    field.MinVolume = req->min_volume;
    field.ContingentCondition = req->contingent_condition;
    field.StopPrice = req->stop_price;
    field.ForceCloseReason = req->force_close_reason;
    field.IsAutoSuspend = req->is_auto_suspend;
    field.UserForceClose = req->user_force_close;
    field.RequestID = req->request_id;
    return handle->api->ReqOrderInsert(&field, request_id);
}

int32_t ctp_trader_req_order_action(
    CtpTraderHandle* handle,
    const CtpReqOrderAction* req,
    int32_t request_id
) {
    if (!handle || !handle->api || !req) {
        return -1;
    }
    CThostFtdcInputOrderActionField field{};
    copy_cstr(field.BrokerID, req->broker_id);
    copy_cstr(field.InvestorID, req->investor_id);
    copy_cstr(field.InstrumentID, req->instrument_id);
    copy_cstr(field.ExchangeID, req->exchange_id);
    copy_cstr(field.OrderRef, req->order_ref);
    copy_cstr(field.OrderSysID, req->order_sys_id);
    field.FrontID = req->front_id;
    field.SessionID = req->session_id;
    field.ActionFlag = req->action_flag;
    field.LimitPrice = req->limit_price;
    field.VolumeChange = req->volume_change;
    copy_cstr(field.UserID, req->user_id);
    field.RequestID = req->request_id;
    return handle->api->ReqOrderAction(&field, request_id);
}

/* ---- Market Data API ---- */

CtpMdHandle* ctp_md_create(
    const char* flow_path,
    bool is_using_udp,
    bool is_multicast,
    bool is_production_mode,
    const CtpMdCallbacks* callbacks,
    void* user_data
) {
    CThostFtdcMdApi* api = CThostFtdcMdApi::CreateFtdcMdApi(
        flow_path ? flow_path : "",
        is_using_udp,
        is_multicast,
        is_production_mode
    );
    if (!api) {
        return nullptr;
    }
    CtpMdCallbacks cbs{};
    if (callbacks) {
        cbs = *callbacks;
    }
    auto* spi = new MdSpiBridge(cbs, user_data);
    api->RegisterSpi(spi);
    return new CtpMdHandle{api, spi};
}

void ctp_md_register_front(CtpMdHandle* handle, const char* front_addr) {
    if (!handle || !handle->api || !front_addr) {
        return;
    }
    std::string buf(front_addr);
    handle->api->RegisterFront(buf.data());
}

void ctp_md_init(CtpMdHandle* handle) {
    if (!handle || !handle->api) {
        return;
    }
    handle->api->Init();
}

void ctp_md_destroy(CtpMdHandle* handle) {
    if (!handle) {
        return;
    }
    if (handle->api) {
        handle->api->RegisterSpi(nullptr);
        handle->api->Release();
        handle->api = nullptr;
    }
    delete handle->spi;
    handle->spi = nullptr;
    delete handle;
}

int32_t ctp_md_req_user_login(
    CtpMdHandle* handle,
    const CtpReqUserLogin* req,
    int32_t request_id
) {
    if (!handle || !handle->api || !req) {
        return -1;
    }
    CThostFtdcReqUserLoginField field{};
    copy_cstr(field.BrokerID, req->broker_id);
    copy_cstr(field.UserID, req->user_id);
    copy_cstr(field.Password, req->password);
    copy_cstr(field.UserProductInfo, req->user_product_info);
    return handle->api->ReqUserLogin(&field, request_id);
}

int32_t ctp_md_subscribe_market_data(
    CtpMdHandle* handle,
    const char* const* instruments,
    int32_t count
) {
    if (!handle || !handle->api || !instruments || count <= 0) {
        return -1;
    }
    std::vector<std::string> owned;
    owned.reserve(static_cast<size_t>(count));
    for (int32_t i = 0; i < count; ++i) {
        owned.emplace_back(instruments[i] ? instruments[i] : "");
    }
    std::vector<char*> ptrs;
    ptrs.reserve(owned.size());
    for (auto& s : owned) {
        ptrs.push_back(s.data());
    }
    return handle->api->SubscribeMarketData(ptrs.data(), count);
}

int32_t ctp_md_unsubscribe_market_data(
    CtpMdHandle* handle,
    const char* const* instruments,
    int32_t count
) {
    if (!handle || !handle->api || !instruments || count <= 0) {
        return -1;
    }
    std::vector<std::string> owned;
    owned.reserve(static_cast<size_t>(count));
    for (int32_t i = 0; i < count; ++i) {
        owned.emplace_back(instruments[i] ? instruments[i] : "");
    }
    std::vector<char*> ptrs;
    ptrs.reserve(owned.size());
    for (auto& s : owned) {
        ptrs.push_back(s.data());
    }
    return handle->api->UnSubscribeMarketData(ptrs.data(), count);
}

} // extern "C"
